//! Kept copies of linked servers' songs (stage 4): plain files in the
//! copies folder, listed in `linked_tracks.copy_path`, and the artists and
//! albums chosen to keep (`linked_keep`).

use serde::Serialize;
use sqlx::FromRow;

use crate::{now_ms, Result, Store};

/// What a copy's place is worked out from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, FromRow)]
pub struct CopyFacts {
    pub track_id: i64,
    pub server_id: String,
    pub their_id: i64,
    /// The made-up path, for the extension.
    pub path: String,
    pub size: i64,
    pub title: String,
    pub artist: Option<String>,
    /// Whose album it's filed under.
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<i64>,
    pub disc_no: Option<i64>,
    pub track_no: Option<i64>,
    pub genre: Option<String>,
    /// regular, various or soundtracks.
    pub kind: String,
    /// Discs on its album.
    pub discs: i64,
    pub copy_path: Option<String>,
}

/// A kept copy.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct KeptCopy {
    pub track_id: i64,
    pub server_id: String,
    pub copy_path: String,
    pub copy_size: i64,
}

/// What keeping copies of one server's songs would take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, FromRow)]
pub struct KeepSize {
    pub songs: i64,
    pub bytes: i64,
}

/// Songs a choice keeps: shown, not the library's own, and for "chosen"
/// only the chosen artists' and albums'.
macro_rules! to_keep {
    () => {
        " FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
          WHERE lt.server_id = ?1 AND lt.hidden = '' AND lt.copy_path IS NULL
            AND (?2 = 0
                 OR t.album_id IN (SELECT item_id FROM linked_keep WHERE kind = 'album')
                 OR t.artist_id IN (SELECT item_id FROM linked_keep WHERE kind = 'artist')
                 OR (SELECT al.artist_id FROM albums al WHERE al.id = t.album_id)
                    IN (SELECT item_id FROM linked_keep WHERE kind = 'artist')
                 OR t.id IN (SELECT ta.track_id FROM track_artists ta
                             WHERE ta.artist_id IN (SELECT item_id FROM linked_keep WHERE kind = 'artist')))"
    };
}

/// A kept song is chosen: its album or one of its artists is.
macro_rules! chosen {
    () => {
        "(t.album_id IN (SELECT item_id FROM linked_keep WHERE kind = 'album')
          OR (SELECT al.artist_id FROM albums al WHERE al.id = t.album_id)
             IN (SELECT item_id FROM linked_keep WHERE kind = 'artist')
          OR t.id IN (SELECT ta.track_id FROM track_artists ta
                      WHERE ta.artist_id IN (SELECT item_id FROM linked_keep WHERE kind = 'artist')))"
    };
}

impl Store {
    /// The owner's side: whether the other side may keep copies, and for
    /// how long once this side can't be reached.
    pub async fn set_link_copies(
        &self,
        id: i64,
        allowed: bool,
        lease_hours: Option<i64>,
    ) -> Result<()> {
        sqlx::query("UPDATE links SET copies_allowed = ?, lease_hours = ? WHERE id = ?")
            .bind(allowed)
            .bind(lease_hours)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// What the other side last said about keeping copies of its music.
    pub async fn set_their_copies(
        &self,
        id: i64,
        allowed: bool,
        lease_hours: Option<i64>,
    ) -> Result<()> {
        sqlx::query("UPDATE links SET their_copies = ?, their_lease_hours = ? WHERE id = ?")
            .bind(allowed)
            .bind(lease_hours)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// What this side keeps of the other's music.
    pub async fn set_link_keep(&self, id: i64, keep: &str) -> Result<()> {
        sqlx::query("UPDATE links SET keep = ? WHERE id = ?")
            .bind(keep)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Facts for working out copies' places.
    pub async fn copy_facts(&self, ids: &[i64]) -> Result<Vec<CopyFacts>> {
        Ok(sqlx::query_as(concat!(
            "SELECT t.id AS track_id, lt.server_id, lt.their_id, t.path, coalesce(t.size, 0) AS size,
                    t.title, t.artist,
                    coalesce(nullif(t.album_artist, ''), ar.name, t.artist) AS album_artist,
                    t.album, t.year, t.disc_no, t.track_no,
                    coalesce(t.chosen_genre, t.genre) AS genre,
                    CASE WHEN al.id IS NULL THEN 'regular' ELSE ",
            crate::library::album_kind!(),
            " END AS kind,
                    coalesce((SELECT max(coalesce(d.disc_no, 1)) FROM tracks d
                              WHERE d.album_id = t.album_id AND d.album_id IS NOT NULL), 1) AS discs,
                    lt.copy_path
             FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
             LEFT JOIN albums al ON al.id = t.album_id
             LEFT JOIN artists ar ON ar.id = al.artist_id
             WHERE t.id IN (SELECT value FROM json_each(?))"
        ))
        .bind(crate::library::json_ids(ids))
        .fetch_all(&self.pool)
        .await?)
    }

    /// A few linked songs of each kind of album, to preview the patterns.
    pub async fn copy_samples(&self) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT id FROM (
               SELECT t.id, row_number() OVER (PARTITION BY ",
            crate::library::album_kind!(),
            ", (SELECT max(coalesce(d.disc_no, 1)) FROM tracks d WHERE d.album_id = t.album_id) > 1
                    ORDER BY t.id) AS n
               FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
               JOIN albums al ON al.id = t.album_id JOIN artists ar ON ar.id = al.artist_id
               WHERE lt.hidden IN ('', 'same', 'away'))
             WHERE n <= 2 LIMIT 12"
        ))
        .fetch_all(&self.pool)
        .await?)
    }

    /// Every kept copy, or one server's.
    pub async fn kept_copies(&self, server_id: Option<&str>) -> Result<Vec<KeptCopy>> {
        Ok(sqlx::query_as(
            "SELECT track_id, server_id, copy_path, coalesce(copy_size, 0) AS copy_size
             FROM linked_tracks WHERE copy_path IS NOT NULL AND (?1 IS NULL OR server_id = ?1)",
        )
        .bind(server_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Copies of songs no longer shared, of servers no longer linked or that
    /// no longer allow copies: to delete.
    pub async fn copies_to_drop(&self) -> Result<Vec<KeptCopy>> {
        Ok(sqlx::query_as(
            "SELECT lt.track_id, lt.server_id, lt.copy_path, coalesce(lt.copy_size, 0) AS copy_size
             FROM linked_tracks lt LEFT JOIN links l ON l.server_id = lt.server_id
             WHERE lt.copy_path IS NOT NULL
               AND (lt.hidden = 'gone' OR l.id IS NULL OR l.status <> 'linked'
                    OR l.their_copies = 0 OR l.keep = 'never')",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Copies that may go to make room, least recently used first: not of
    /// chosen artists or albums.
    pub async fn copies_to_make_room(&self) -> Result<Vec<KeptCopy>> {
        Ok(sqlx::query_as(concat!(
            "SELECT lt.track_id, lt.server_id, lt.copy_path, coalesce(lt.copy_size, 0) AS copy_size
             FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
             JOIN links l ON l.server_id = lt.server_id
             WHERE lt.copy_path IS NOT NULL AND l.keep <> 'everything' AND NOT ",
            chosen!(),
            " ORDER BY coalesce(lt.copy_used, lt.copy_at)"
        ))
        .fetch_all(&self.pool)
        .await?)
    }

    /// Bytes kept in all.
    pub async fn kept_bytes(&self) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT coalesce(sum(copy_size), 0) FROM linked_tracks WHERE copy_path IS NOT NULL",
        )
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn save_copy(&self, track_id: i64, path: &str, size: i64) -> Result<()> {
        let now = now_ms();
        sqlx::query(
            "UPDATE linked_tracks SET copy_path = ?, copy_size = ?, copy_at = ?, copy_used = ?
             WHERE track_id = ?",
        )
        .bind(path)
        .bind(size)
        .bind(now)
        .bind(now)
        .bind(track_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn forget_copy(&self, track_id: i64) -> Result<()> {
        sqlx::query(
            "UPDATE linked_tracks SET copy_path = NULL, copy_size = NULL, copy_at = NULL, copy_used = NULL
             WHERE track_id = ?",
        )
        .bind(track_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Copies were played.
    pub async fn copies_used(&self, ids: &[i64]) -> Result<()> {
        sqlx::query(
            "UPDATE linked_tracks SET copy_used = ?
             WHERE copy_path IS NOT NULL AND track_id IN (SELECT value FROM json_each(?))",
        )
        .bind(now_ms())
        .bind(crate::library::json_ids(ids))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The songs a choice would keep of one server, soonest first, with
    /// their size: everything it lacks, or only what's chosen.
    pub async fn songs_to_keep(
        &self,
        server_id: &str,
        chosen_only: bool,
        limit: i64,
    ) -> Result<Vec<(i64, i64)>> {
        Ok(sqlx::query_as(concat!(
            "SELECT t.id, coalesce(t.size, 0)",
            to_keep!(),
            " ORDER BY t.album_id, t.disc_no, t.track_no, t.id LIMIT ?3"
        ))
        .bind(server_id)
        .bind(chosen_only)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    /// How many songs and bytes a choice would add for one server.
    pub async fn keep_size(&self, server_id: &str, chosen_only: bool) -> Result<KeepSize> {
        Ok(sqlx::query_as(concat!(
            "SELECT count(*) AS songs, coalesce(sum(coalesce(t.size, 0)), 0) AS bytes",
            to_keep!()
        ))
        .bind(server_id)
        .bind(chosen_only)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Chooses an artist or album to keep, or stops choosing it.
    pub async fn set_keep_choice(&self, kind: &str, item_id: i64, on: bool) -> Result<()> {
        if on {
            sqlx::query("INSERT OR IGNORE INTO linked_keep (kind, item_id) VALUES (?, ?)")
                .bind(kind)
                .bind(item_id)
                .execute(&self.pool)
                .await?;
        } else {
            sqlx::query("DELETE FROM linked_keep WHERE kind = ? AND item_id = ?")
                .bind(kind)
                .bind(item_id)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    pub async fn is_keep_choice(&self, kind: &str, item_id: i64) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT count(*) > 0 FROM linked_keep WHERE kind = ? AND item_id = ?",
        )
        .bind(kind)
        .bind(item_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Whether an artist or album has songs from a linked server.
    pub async fn has_linked_songs(&self, kind: &str, item_id: i64) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tracks t
               WHERE t.linked = 1 AND t.removed_at IS NULL
                 AND ((?1 = 'album' AND t.album_id = ?2)
                      OR (?1 = 'artist' AND (t.artist_id = ?2
                          OR t.id IN (SELECT track_id FROM track_artists WHERE artist_id = ?2)
                          OR t.album_id IN (SELECT id FROM albums WHERE artist_id = ?2)))))",
        )
        .bind(kind)
        .bind(item_id)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Of `ids`, linked songs a device must no longer keep: no longer
    /// shared, the link ended, the owner stopped allowing copies, or its
    /// server hasn't answered for longer than the lease.
    pub async fn withdrawn_linked(&self, ids: &[i64]) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT lt.track_id FROM linked_tracks lt
               LEFT JOIN links l ON l.server_id = lt.server_id
             WHERE lt.track_id IN (SELECT value FROM json_each(?1))
               AND (lt.hidden = 'gone' OR l.id IS NULL OR l.status <> 'linked' OR l.their_copies = 0
                    OR (l.their_lease_hours IS NOT NULL
                        AND ?2 - coalesce(l.last_contact, l.linked_at, ?2) > l.their_lease_hours * 3600000))",
        )
        .bind(crate::library::json_ids(ids))
        .bind(now_ms())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Whether a song may be downloaded to keep on a device: the library's
    /// own always, a linked server's only while its owner allows copies.
    pub async fn may_keep_on_device(&self, track_id: i64) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM linked_tracks lt
               LEFT JOIN links l ON l.server_id = lt.server_id
             WHERE lt.track_id = ? AND (l.id IS NULL OR l.status <> 'linked' OR l.their_copies = 0))",
        )
        .bind(track_id)
        .fetch_one(&self.pool)
        .await?)
    }
}
