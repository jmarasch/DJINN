//! Songs from linked servers. They're rows in `tracks` (marked `linked`),
//! so the queue, playlists, search and stats work by id, with a made-up
//! path (`djinn-link://<server>/<folder no>/<path inside it>`) and a row in
//! `linked_tracks` saying whose song it is. A hidden one has `removed_at`
//! set, like a song whose file went away, so every list leaves it out and
//! it comes back with its plays and playlist places when shown again.
//!
//! The other half, what this server shares, is `shared_songs`.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Sqlite, Transaction};

use crate::library::save_track;
use crate::{now_ms, Result, ScannedTrack, Store};

/// Where every linked song's made-up path starts.
pub const LINKED_PATH_PREFIX: &str = "djinn-link://";

/// Why a linked song is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    /// Its server can't be reached.
    Away,
    /// The library has its own copy.
    Same,
    /// No longer shared, or the link ended.
    Gone,
}

impl Hidden {
    fn as_str(self) -> &'static str {
        match self {
            Hidden::Away => "away",
            Hidden::Same => "same",
            Hidden::Gone => "gone",
        }
    }
}

/// A song as this server shares it with a linked one: what its library
/// shows (tag corrections and chosen genres already applied).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, FromRow)]
pub struct SharedSong {
    pub id: i64,
    /// The file here; the server sends only the part inside its shared
    /// folder, after the folder's number.
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    /// The album's artist as this library files it.
    pub album_owner: Option<String>,
    /// Each credited artist as `[name, featured]`, a JSON array.
    pub credits: String,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub year: Option<i64>,
    /// The genre this library settled on, else the file's.
    pub genre: Option<String>,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub codec: Option<String>,
    pub embedded_art: Option<String>,
    pub folder_art: Option<String>,
    pub artist_art: Option<String>,
    pub rg_track_gain: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_gain: Option<f64>,
    pub rg_album_peak: Option<f64>,
    pub loudness_lufs: Option<f64>,
    pub loudness_peak: Option<f64>,
}

/// A linked server's song to save here.
#[derive(Clone, Debug)]
pub struct LinkedSave {
    /// The song's id on its own server.
    pub their_id: i64,
    /// A fingerprint of what was sent, to fetch only changes next time.
    pub version: String,
    /// The song, its path already made up.
    pub track: ScannedTrack,
    pub loudness_lufs: Option<f64>,
    pub loudness_peak: Option<f64>,
}

/// A linked song as kept here, for working out what changed.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct LinkedKept {
    pub track_id: i64,
    pub their_id: i64,
    pub version: String,
    /// '' when shown, else why not.
    pub hidden: String,
}

/// How many of a linked server's songs show, and why the rest don't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, FromRow)]
pub struct LinkedCounts {
    pub server_id: String,
    pub shown: i64,
    /// Hidden because the library has its own copy.
    pub same: i64,
    pub away: i64,
    pub gone: i64,
    /// Songs with a kept copy, and their size in bytes.
    pub kept: i64,
    pub kept_bytes: i64,
}

impl Store {
    /// Every song in these folders (a JSON array of paths), for a linked
    /// server. Linked servers' songs are never passed on.
    pub async fn shared_songs(&self, folders: &str) -> Result<Vec<SharedSong>> {
        Ok(sqlx::query_as(
            "SELECT t.id, t.path, t.size, t.mtime, t.title, t.artist, t.album, t.album_artist,
                    (SELECT ar.name FROM albums al JOIN artists ar ON ar.id = al.artist_id
                     WHERE al.id = t.album_id) AS album_owner,
                    coalesce((SELECT json_group_array(json_array(ar.name, ta.featured))
                              FROM (SELECT * FROM track_artists WHERE track_id = t.id
                                    ORDER BY position) ta
                              JOIN artists ar ON ar.id = ta.artist_id), '[]') AS credits,
                    t.track_no, t.disc_no, t.year,
                    nullif(coalesce(t.chosen_genre, t.genre), '') AS genre,
                    t.duration_ms, t.sample_rate, t.channels, t.codec,
                    t.embedded_art, t.folder_art, t.artist_art,
                    t.rg_track_gain, t.rg_track_peak, t.rg_album_gain, t.rg_album_peak,
                    t.loudness_lufs, t.loudness_peak
             FROM tracks t
             WHERE t.removed_at IS NULL AND t.linked = 0
               AND EXISTS (SELECT 1 FROM json_each(?) f
                           WHERE substr(t.path, 1, length(f.value)) = f.value)
             ORDER BY t.id",
        )
        .bind(folders)
        .fetch_all(&self.pool)
        .await?)
    }

    /// What changes when the library a linked server sees changes: the
    /// lists' version and the latest loudness measured.
    pub async fn shared_stamp(&self) -> Result<String> {
        let (version, measured): (i64, Option<i64>) = sqlx::query_as(
            "SELECT (SELECT version FROM browse_version),
                    (SELECT max(loudness_checked_at) FROM tracks WHERE linked = 0)",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(format!("{version}.{}", measured.unwrap_or(0)))
    }

    /// A linked server's songs as kept here.
    pub async fn linked_kept(&self, server_id: &str) -> Result<Vec<LinkedKept>> {
        Ok(sqlx::query_as(
            "SELECT track_id, their_id, version, hidden FROM linked_tracks WHERE server_id = ?",
        )
        .bind(server_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Saves a linked server's songs, new or changed, in one transaction.
    /// A song hidden as away or gone shows again; one hidden as a copy
    /// stays hidden until the next copy check.
    pub async fn save_linked_songs(&self, server_id: &str, songs: &[LinkedSave]) -> Result<()> {
        let mut tx = self.write().await?;
        let now = now_ms();
        for song in songs {
            // A song that moved on its server keeps its row here.
            let before: Option<(i64, String)> = sqlx::query_as(
                "SELECT t.id, t.path FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
                 WHERE lt.server_id = ? AND lt.their_id = ?",
            )
            .bind(server_id)
            .bind(song.their_id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((id, path)) = before {
                if path != song.track.path {
                    sqlx::query("UPDATE OR IGNORE tracks SET path = ? WHERE id = ?")
                        .bind(&song.track.path)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            let id = save_track(&mut tx, &song.track, now).await?;
            sqlx::query(
                "UPDATE tracks SET linked = 1, loudness_lufs = ?, loudness_peak = ?,
                        loudness_checked_at = CASE WHEN ? IS NULL THEN NULL ELSE ? END
                 WHERE id = ?",
            )
            .bind(song.loudness_lufs)
            .bind(song.loudness_peak)
            .bind(song.loudness_lufs)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM linked_tracks WHERE track_id = ? AND (server_id <> ? OR their_id <> ?)",
            )
            .bind(id)
            .bind(server_id)
            .bind(song.their_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO linked_tracks (track_id, server_id, their_id, version)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT (server_id, their_id) DO UPDATE SET
                    track_id = excluded.track_id, version = excluded.version,
                    hidden = CASE WHEN hidden = 'same' THEN 'same' ELSE '' END",
            )
            .bind(id)
            .bind(server_id)
            .bind(song.their_id)
            .bind(&song.version)
            .execute(&mut *tx)
            .await?;
        }
        sync_removed(&mut tx, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Hides a linked server's songs: these (their ids), or with None all
    /// of them. Away only hides shown songs with no kept copy; gone hides any.
    pub async fn hide_linked(
        &self,
        server_id: &str,
        their_ids: Option<&[i64]>,
        why: Hidden,
    ) -> Result<u64> {
        let mut tx = self.write().await?;
        let ids = their_ids.map(crate::library::json_ids);
        let changed = sqlx::query(
            "UPDATE linked_tracks SET hidden = ?1, same_as = NULL
             WHERE server_id = ?2 AND hidden <> ?1
               AND (?1 <> 'away' OR (hidden = '' AND copy_path IS NULL))
               AND (?3 IS NULL OR their_id IN (SELECT value FROM json_each(?3)))",
        )
        .bind(why.as_str())
        .bind(server_id)
        .bind(ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sync_removed(&mut tx, now_ms()).await?;
        tx.commit().await?;
        Ok(changed)
    }

    /// Shows a linked server's songs hidden as away, now it answers.
    pub async fn back_linked(&self, server_id: &str) -> Result<u64> {
        let mut tx = self.write().await?;
        let changed = sqlx::query(
            "UPDATE linked_tracks SET hidden = '' WHERE server_id = ? AND hidden = 'away'",
        )
        .bind(server_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sync_removed(&mut tx, now_ms()).await?;
        tx.commit().await?;
        Ok(changed)
    }

    /// Linked songs that may be copies of the library's own: every one
    /// shown or hidden as a copy, for the copy check.
    pub async fn linked_song_facts(&self) -> Result<Vec<crate::SongFacts>> {
        Ok(sqlx::query_as(
            "SELECT t.id, t.path, t.title, t.artist, t.album_artist, t.duration_ms
             FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
             WHERE lt.hidden IN ('', 'same')",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Sets which linked songs are copies of the library's own (linked
    /// song, own song): those hide, and ones no longer copies show.
    pub async fn set_linked_copies(&self, copies: &[(i64, i64)]) -> Result<u64> {
        let mut tx = self.write().await?;
        let ids = crate::library::json_ids(&copies.iter().map(|c| c.0).collect::<Vec<_>>());
        let mut changed = sqlx::query(
            "UPDATE linked_tracks SET hidden = '', same_as = NULL
             WHERE hidden = 'same' AND track_id NOT IN (SELECT value FROM json_each(?))",
        )
        .bind(ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        for (linked, own) in copies {
            changed += sqlx::query(
                "UPDATE linked_tracks SET hidden = 'same', same_as = ?
                 WHERE track_id = ? AND (hidden = '' OR (hidden = 'same' AND same_as IS NOT ?))",
            )
            .bind(own)
            .bind(linked)
            .bind(own)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        sync_removed(&mut tx, now_ms()).await?;
        tx.commit().await?;
        Ok(changed)
    }

    /// Per linked server: songs shown and hidden.
    pub async fn linked_counts(&self) -> Result<Vec<LinkedCounts>> {
        Ok(sqlx::query_as(
            "SELECT server_id,
                    count(*) FILTER (WHERE hidden = '') AS shown,
                    count(*) FILTER (WHERE hidden = 'same') AS same,
                    count(*) FILTER (WHERE hidden = 'away') AS away,
                    count(*) FILTER (WHERE hidden = 'gone') AS gone,
                    count(copy_path) AS kept,
                    coalesce(sum(copy_size), 0) AS kept_bytes
             FROM linked_tracks GROUP BY server_id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// The catalog stamp last fetched from a linked server.
    pub async fn set_link_catalog(&self, id: i64, catalog: &str) -> Result<()> {
        sqlx::query("UPDATE links SET catalog = ?, catalog_at = ? WHERE id = ?")
            .bind(catalog)
            .bind(now_ms())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Forgets every catalog stamp, so each linked server's list is
    /// compared again at its next check-in (once at each start, which also
    /// puts back songs a reset took away).
    pub async fn forget_link_catalogs(&self) -> Result<()> {
        sqlx::query("UPDATE links SET catalog = ''")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Whether a picture is one a linked server's song uses (and so may be
    /// fetched from it), and from which server.
    pub async fn linked_art_server(&self, hash: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT lt.server_id FROM tracks t JOIN linked_tracks lt ON lt.track_id = t.id
             WHERE t.linked = 1 AND lt.hidden <> 'gone'
               AND (t.embedded_art = ?1 OR t.folder_art = ?1 OR t.artist_art = ?1)
             LIMIT 1",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Where a linked song comes from: its server, its id there and its
    /// file's extension. None for the library's own songs.
    pub async fn linked_source(&self, track_id: i64) -> Result<Option<LinkedSource>> {
        Ok(sqlx::query_as(
            "SELECT lt.server_id, lt.their_id, t.path FROM tracks t
               JOIN linked_tracks lt ON lt.track_id = t.id
             WHERE t.id = ? AND t.linked = 1",
        )
        .bind(track_id)
        .fetch_optional(&self.pool)
        .await?
        .map(|(server_id, their_id, path): (String, i64, String)| {
            let ext = std::path::Path::new(&path)
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
                .unwrap_or("bin")
                .to_ascii_lowercase();
            LinkedSource {
                server_id,
                their_id,
                ext,
            }
        }))
    }

    /// Which of `ids` are linked servers' songs.
    pub async fn linked_among(&self, ids: &[i64]) -> Result<Vec<i64>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(sqlx::query_scalar(
            "SELECT id FROM tracks WHERE linked = 1
               AND id IN (SELECT value FROM json_each(?))",
        )
        .bind(crate::library::json_ids(ids))
        .fetch_all(&self.pool)
        .await?)
    }

    /// The song with this id, if it's the library's own, in one of
    /// `folders` and not removed: what a linked server may fetch.
    pub async fn shared_song_path(&self, folders: &str, id: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT t.path FROM tracks t
             WHERE t.id = ? AND t.linked = 0 AND t.removed_at IS NULL
               AND EXISTS (SELECT 1 FROM json_each(?) f
                           WHERE substr(t.path, 1, length(f.value)) = f.value)",
        )
        .bind(id)
        .bind(folders)
        .fetch_optional(&self.pool)
        .await?)
    }
}

/// Where a linked song's file comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedSource {
    pub server_id: String,
    pub their_id: i64,
    pub ext: String,
}

/// Puts `removed_at` in step with `linked_tracks.hidden`.
async fn sync_removed(tx: &mut Transaction<'_, Sqlite>, now: i64) -> Result<()> {
    sqlx::query(
        "UPDATE tracks SET removed_at = ? WHERE linked = 1 AND removed_at IS NULL
           AND id IN (SELECT track_id FROM linked_tracks WHERE hidden <> '')",
    )
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE tracks SET removed_at = NULL WHERE linked = 1 AND removed_at IS NOT NULL
           AND id IN (SELECT track_id FROM linked_tracks WHERE hidden = '')",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(path: &str, title: &str) -> ScannedTrack {
        ScannedTrack {
            path: path.into(),
            size: 10,
            mtime: 1,
            title: title.into(),
            artist: Some("Kitchen Band".into()),
            album: Some("First".into()),
            duration_ms: Some(200_000),
            ..Default::default()
        }
    }

    fn linked(their_id: i64, title: &str) -> LinkedSave {
        LinkedSave {
            their_id,
            version: "v1".into(),
            track: song(
                &format!("{LINKED_PATH_PREFIX}srv/0/Kitchen Band/First/{their_id}.flac"),
                title,
            ),
            loudness_lufs: Some(-9.0),
            loudness_peak: Some(0.9),
        }
    }

    async fn shown(store: &Store) -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM tracks WHERE removed_at IS NULL ORDER BY title")
            .fetch_all(&store.pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn linked_songs_show_hide_and_never_reach_file_work() {
        let store = Store::open_in_memory().await.unwrap();
        store
            .save_scanned(&[song("/m/own.flac", "Own")])
            .await
            .unwrap();
        store
            .save_linked_songs("srv", &[linked(1, "Theirs"), linked(2, "Other")])
            .await
            .unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own", "Theirs"]);

        // Nothing that opens files sees them.
        let known = store.known_files().await.unwrap();
        assert_eq!(known.len(), 1);
        let theirs = store.linked_kept("srv").await.unwrap();
        let id = theirs.iter().find(|k| k.their_id == 1).unwrap().track_id;
        assert_eq!(store.track_path(id).await.unwrap(), None);
        assert!(store.track_paths(&[id]).await.unwrap().is_empty());
        assert_eq!(store.song_file(id).await.unwrap(), None);

        // Away hides them, an answer shows them again.
        store.hide_linked("srv", None, Hidden::Away).await.unwrap();
        assert_eq!(shown(&store).await, ["Own"]);
        store.back_linked("srv").await.unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own", "Theirs"]);

        // A copy of the library's own hides until it isn't one.
        store.set_linked_copies(&[(id, 1)]).await.unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own"]);
        // Saving it again (changed there) keeps it hidden as a copy.
        store
            .save_linked_songs("srv", &[linked(1, "Theirs")])
            .await
            .unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own"]);
        store.set_linked_copies(&[]).await.unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own", "Theirs"]);

        // Gone hides even what was away, and a new catalog brings it back.
        store
            .hide_linked("srv", Some(&[2]), Hidden::Gone)
            .await
            .unwrap();
        store.hide_linked("srv", None, Hidden::Away).await.unwrap();
        let counts = store.linked_counts().await.unwrap();
        assert_eq!((counts[0].away, counts[0].gone), (1, 1));
        store
            .save_linked_songs("srv", &[linked(2, "Other")])
            .await
            .unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own"]);

        // A song that moved on its server keeps its row (and its plays).
        let mut moved = linked(2, "Other");
        moved.track.path = format!("{LINKED_PATH_PREFIX}srv/0/Elsewhere/2.flac");
        store.save_linked_songs("srv", &[moved]).await.unwrap();
        let after = store.linked_kept("srv").await.unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(
            after.iter().find(|k| k.their_id == 2).unwrap().track_id,
            theirs.iter().find(|k| k.their_id == 2).unwrap().track_id
        );
    }

    #[tokio::test]
    async fn only_the_library_s_own_songs_are_shared() {
        let store = Store::open_in_memory().await.unwrap();
        let mut own = song("/m/a/own.flac", "Own");
        own.credits = vec![("Kitchen Band".into(), false), ("Hall Singer".into(), true)];
        store
            .save_scanned(&[own, song("/x/b.flac", "Elsewhere")])
            .await
            .unwrap();
        store
            .save_linked_songs("srv", &[linked(1, "Theirs")])
            .await
            .unwrap();
        let shared = store
            .shared_songs(r#"["/m/", "djinn-link://"]"#)
            .await
            .unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].title, "Own");
        assert_eq!(shared[0].album_owner.as_deref(), Some("Kitchen Band"));
        assert_eq!(
            shared[0].credits,
            r#"[["Kitchen Band",0],["Hall Singer",1]]"#
        );
        assert_eq!(shared[0].genre, None);
        let a = store.shared_stamp().await.unwrap();
        store
            .save_scanned(&[song("/m/a/new.flac", "New")])
            .await
            .unwrap();
        assert_ne!(store.shared_stamp().await.unwrap(), a);
    }
}
