//! Linked servers: other DJINNs whose music shows in this library. Asking,
//! accepting and the check-ins are in `djinn-server::links`; this keeps the
//! list.

use serde::Serialize;
use sqlx::FromRow;

use crate::{now_ms, Result, Store};

/// How many link requests may wait for an answer at once.
pub const MAX_WAITING_LINKS: i64 = 5;

#[derive(Clone, Debug, PartialEq, Serialize, FromRow)]
pub struct Link {
    pub id: i64,
    pub server_id: String,
    pub name: String,
    pub address: String,
    pub fingerprint: String,
    #[serde(skip)]
    pub own_secret: String,
    #[serde(skip)]
    pub their_secret_hash: String,
    /// "asking", "waiting", "linked" or "declined".
    pub status: String,
    /// Library folders shared with the other side, a JSON array.
    pub shared: String,
    pub their_folders: i64,
    pub their_songs: i64,
    pub version: Option<String>,
    pub requested_at: i64,
    pub linked_at: Option<i64>,
    pub last_contact: Option<i64>,
    pub last_heard: Option<i64>,
    pub problem: Option<String>,
    /// The other server's catalog as last fetched ('' never).
    #[serde(skip)]
    pub catalog: String,
    /// The other side may keep copies of this side's music.
    pub copies_allowed: bool,
    /// How long its copies last once this side can't be reached, in hours
    /// (None: no end).
    pub lease_hours: Option<i64>,
    /// The other side lets this one keep copies, as it last said.
    pub their_copies: bool,
    pub their_lease_hours: Option<i64>,
    /// What this side keeps of the other's music: never, played, chosen or
    /// everything.
    pub keep: String,
}

/// A new link, as one side or the other starts it.
pub struct NewLink<'a> {
    pub server_id: &'a str,
    pub name: &'a str,
    pub address: &'a str,
    pub fingerprint: &'a str,
    pub own_secret: &'a str,
    pub their_secret_hash: &'a str,
    pub version: Option<&'a str>,
    pub shared: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// Waiting for this side's admin.
    Waiting,
    /// Linked already.
    Linked,
    /// This side asked the other first, or is linked already with
    /// another secret.
    Taken,
    /// Too many requests already waiting.
    Full,
}

macro_rules! link_columns {
    () => {
        "id, server_id, name, address, fingerprint, own_secret, their_secret_hash, status, shared,
         their_folders, their_songs, version, requested_at, linked_at, last_contact, last_heard, problem, catalog,
         copies_allowed, lease_hours, their_copies, their_lease_hours, keep"
    };
}

impl Store {
    pub async fn links(&self) -> Result<Vec<Link>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            link_columns!(),
            " FROM links ORDER BY status = 'linked', name COLLATE NOCASE, id"
        ))
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn link(&self, id: i64) -> Result<Option<Link>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            link_columns!(),
            " FROM links WHERE id = ?"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn link_by_server(&self, server_id: &str) -> Result<Option<Link>> {
        Ok(sqlx::query_as(concat!(
            "SELECT ",
            link_columns!(),
            " FROM links WHERE server_id = ?"
        ))
        .bind(server_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// True if any link exists, in any state.
    pub async fn has_links(&self) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM links)")
            .fetch_one(&self.pool)
            .await?)
    }

    /// Records that this side asked another server to link. Asking again
    /// (still waiting, or after being declined) replaces the secret, as the
    /// other side just did. False if the two are linked already or the
    /// other side's request is waiting here.
    pub async fn add_asking_link(&self, link: &NewLink<'_>) -> Result<bool> {
        let result = sqlx::query(
            "INSERT INTO links (server_id, name, address, fingerprint, own_secret, status, shared,
                                version, requested_at)
             VALUES (?, ?, ?, ?, ?, 'asking', ?, ?, ?)
             ON CONFLICT (server_id) DO UPDATE SET
                 name = excluded.name, address = excluded.address,
                 fingerprint = excluded.fingerprint, own_secret = excluded.own_secret,
                 status = 'asking', shared = excluded.shared, version = excluded.version,
                 requested_at = excluded.requested_at, problem = NULL
             WHERE links.status IN ('asking', 'declined')",
        )
        .bind(link.server_id)
        .bind(link.name)
        .bind(link.address)
        .bind(link.fingerprint)
        .bind(link.own_secret)
        .bind(link.shared)
        .bind(link.version)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Records another server's request to link, or refreshes one still
    /// waiting (it may have asked again with a new secret).
    pub async fn add_waiting_link(&self, link: &NewLink<'_>) -> Result<Asked> {
        let mut tx = self.write().await?;
        let existing: Option<(String, String)> =
            sqlx::query_as("SELECT status, their_secret_hash FROM links WHERE server_id = ?")
                .bind(link.server_id)
                .fetch_optional(&mut *tx)
                .await?;
        let now = now_ms();
        let asked = match existing {
            Some((status, hash)) if status == "linked" => {
                if hash == link.their_secret_hash {
                    Asked::Linked
                } else {
                    Asked::Taken
                }
            }
            Some((status, _)) if status == "waiting" => {
                sqlx::query(
                    "UPDATE links SET name = ?, address = ?, fingerprint = ?, their_secret_hash = ?,
                                      version = ?, requested_at = ?, last_heard = ?
                     WHERE server_id = ?",
                )
                .bind(link.name)
                .bind(link.address)
                .bind(link.fingerprint)
                .bind(link.their_secret_hash)
                .bind(link.version)
                .bind(now)
                .bind(now)
                .bind(link.server_id)
                .execute(&mut *tx)
                .await?;
                Asked::Waiting
            }
            Some(_) => Asked::Taken,
            None => {
                let waiting: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM links WHERE status = 'waiting'")
                        .fetch_one(&mut *tx)
                        .await?;
                if waiting >= MAX_WAITING_LINKS {
                    Asked::Full
                } else {
                    sqlx::query(
                        "INSERT INTO links (server_id, name, address, fingerprint, own_secret,
                                            their_secret_hash, status, version, requested_at, last_heard)
                         VALUES (?, ?, ?, ?, ?, ?, 'waiting', ?, ?, ?)",
                    )
                    .bind(link.server_id)
                    .bind(link.name)
                    .bind(link.address)
                    .bind(link.fingerprint)
                    .bind(link.own_secret)
                    .bind(link.their_secret_hash)
                    .bind(link.version)
                    .bind(now)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                    Asked::Waiting
                }
            }
        };
        tx.commit().await?;
        Ok(asked)
    }

    /// This side's admin accepts a waiting request, sharing `shared`.
    /// False if it isn't waiting anymore.
    pub async fn accept_link(&self, id: i64, by: i64, shared: &str) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE links SET status = 'linked', linked_at = ?, linked_by = ?, shared = ?
             WHERE id = ? AND status = 'waiting'",
        )
        .bind(now_ms())
        .bind(by)
        .bind(shared)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// The other side accepted this side's request and handed over the
    /// secret it signs with (kept as a hash).
    pub async fn link_accepted(&self, id: i64, their_secret_hash: &str) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE links SET status = 'linked', linked_at = ?, their_secret_hash = ?, problem = NULL
             WHERE id = ? AND status = 'asking'",
        )
        .bind(now_ms())
        .bind(their_secret_hash)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn link_declined(&self, id: i64) -> Result<()> {
        sqlx::query("UPDATE links SET status = 'declined', problem = NULL WHERE id = ? AND status = 'asking'")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Ends a link, declines a request or forgets a declined one.
    pub async fn remove_link(&self, id: i64) -> Result<bool> {
        let result = sqlx::query("DELETE FROM links WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn set_link_shared(&self, id: i64, shared: &str) -> Result<bool> {
        let result = sqlx::query("UPDATE links SET shared = ? WHERE id = ?")
            .bind(shared)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// The other side answered: what it is and shares now.
    pub async fn link_contact(
        &self,
        id: i64,
        name: &str,
        version: Option<&str>,
        folders: i64,
        songs: i64,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE links SET name = ?, version = coalesce(?, version), their_folders = ?,
                              their_songs = ?, last_contact = ?, problem = NULL
             WHERE id = ?",
        )
        .bind(name)
        .bind(version)
        .bind(folders)
        .bind(songs)
        .bind(now_ms())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The other side didn't answer, or not as it should.
    pub async fn link_problem(&self, id: i64, problem: &str) -> Result<()> {
        sqlx::query("UPDATE links SET problem = ? WHERE id = ?")
            .bind(problem)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The other side signed a request here, from `address` (where to reach
    /// it from now on, if given).
    pub async fn link_heard(&self, id: i64, address: Option<&str>) -> Result<()> {
        sqlx::query("UPDATE links SET last_heard = ?, address = coalesce(?, address) WHERE id = ?")
            .bind(now_ms())
            .bind(address)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Songs in the library under any of `folders` (a JSON array of
    /// folders, each ending in a path separator), not counting removed ones.
    pub async fn songs_under(&self, folders: &str) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT count(*) FROM tracks t
             WHERE t.removed_at IS NULL AND t.linked = 0
               AND EXISTS (SELECT 1 FROM json_each(?) f
                           WHERE substr(t.path, 1, length(f.value)) = f.value)",
        )
        .bind(folders)
        .fetch_one(&self.pool)
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Role, ScannedTrack};

    fn new<'a>(server_id: &'a str, hash: &'a str) -> NewLink<'a> {
        NewLink {
            server_id,
            name: "Upstairs",
            address: "https://192.168.1.20:8066",
            fingerprint: "ab",
            own_secret: "mine",
            their_secret_hash: hash,
            version: Some("2026.12.21"),
            shared: "[]",
        }
    }

    #[tokio::test]
    async fn a_request_waits_then_links_and_a_stranger_cant_take_it_over() {
        let store = Store::open_in_memory().await.unwrap();
        assert_eq!(
            store.add_waiting_link(&new("srv-a", "h1")).await.unwrap(),
            Asked::Waiting
        );
        // Asking again before an answer replaces the secret.
        assert_eq!(
            store.add_waiting_link(&new("srv-a", "h2")).await.unwrap(),
            Asked::Waiting
        );
        let link = store.link_by_server("srv-a").await.unwrap().unwrap();
        assert_eq!(link.their_secret_hash, "h2");
        let admin = store.create_user("ada", "h", Role::Admin).await.unwrap();
        assert!(store
            .accept_link(link.id, admin.id, r#"["/m/"]"#)
            .await
            .unwrap());
        assert!(!store.accept_link(link.id, admin.id, "[]").await.unwrap());
        assert_eq!(
            store.add_waiting_link(&new("srv-a", "h2")).await.unwrap(),
            Asked::Linked
        );
        assert_eq!(
            store.add_waiting_link(&new("srv-a", "h3")).await.unwrap(),
            Asked::Taken
        );
        let link = store.link(link.id).await.unwrap().unwrap();
        assert_eq!(link.their_secret_hash, "h2");
        assert_eq!(link.shared, r#"["/m/"]"#);
    }

    #[tokio::test]
    async fn asking_twice_or_answering_your_own_request_is_refused() {
        let store = Store::open_in_memory().await.unwrap();
        assert!(store.add_asking_link(&new("srv-b", "")).await.unwrap());
        // Asking again replaces the secret.
        let again = NewLink {
            own_secret: "newer",
            ..new("srv-b", "")
        };
        assert!(store.add_asking_link(&again).await.unwrap());
        let link = store.link_by_server("srv-b").await.unwrap().unwrap();
        assert_eq!(link.own_secret, "newer");
        store.link_declined(link.id).await.unwrap();
        assert!(
            store.add_asking_link(&new("srv-b", "")).await.unwrap(),
            "again after a no"
        );
        // The server asked can't also show up as asking here.
        assert_eq!(
            store.add_waiting_link(&new("srv-b", "h")).await.unwrap(),
            Asked::Taken
        );
        let link = store.link_by_server("srv-b").await.unwrap().unwrap();
        assert_eq!(link.status, "asking");
        assert!(store.link_accepted(link.id, "theirs").await.unwrap());
        let link = store.link(link.id).await.unwrap().unwrap();
        assert_eq!(
            (link.status.as_str(), link.their_secret_hash.as_str()),
            ("linked", "theirs")
        );
        assert!(
            !store.add_asking_link(&new("srv-b", "")).await.unwrap(),
            "linked already"
        );
        assert!(store.remove_link(link.id).await.unwrap());
        assert!(!store.has_links().await.unwrap());
    }

    #[tokio::test]
    async fn only_so_many_requests_wait() {
        let store = Store::open_in_memory().await.unwrap();
        for i in 0..MAX_WAITING_LINKS {
            let id = format!("srv-{i}");
            assert_eq!(
                store.add_waiting_link(&new(&id, "h")).await.unwrap(),
                Asked::Waiting
            );
        }
        assert_eq!(
            store.add_waiting_link(&new("srv-x", "h")).await.unwrap(),
            Asked::Full
        );
    }

    #[tokio::test]
    async fn songs_are_counted_only_under_shared_folders() {
        let store = Store::open_in_memory().await.unwrap();
        let track = |path: &str| ScannedTrack {
            path: path.into(),
            title: "Song".into(),
            ..ScannedTrack::default()
        };
        store
            .save_scanned(&[
                track("/m/a/1.flac"),
                track("/m/b/2.flac"),
                track("/mx/3.flac"),
            ])
            .await
            .unwrap();
        assert_eq!(store.songs_under(r#"["/m/"]"#).await.unwrap(), 2);
        assert_eq!(store.songs_under(r#"["/m/a/", "/mx/"]"#).await.unwrap(), 2);
        assert_eq!(store.songs_under("[]").await.unwrap(), 0);
    }
}
