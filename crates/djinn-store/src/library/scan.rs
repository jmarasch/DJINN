//! Saving what the scanner found: songs, albums, artists, artwork, and
//! songs whose files went away.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Store {
    pub async fn known_files(&self) -> Result<Vec<KnownFile>> {
        let files = sqlx::query_as(
            "SELECT id, path, size, mtime, removed_at IS NOT NULL AS removed FROM tracks WHERE linked = 0",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(files)
    }

    /// Songs whose tags couldn't be read last time, which every library
    /// check reads again (a newer DJINN may manage what an older one didn't).
    pub async fn unreadable_tag_paths(&self) -> Result<Vec<String>> {
        let paths = sqlx::query_scalar("SELECT path FROM scan_problems WHERE kind = 'tags'")
            .fetch_all(&self.pool)
            .await?;
        Ok(paths)
    }

    /// Inserts or updates scanned files in one transaction.
    pub async fn save_scanned(&self, tracks: &[ScannedTrack]) -> Result<()> {
        let mut tx = self.write().await?;
        let now = now_ms();
        for track in tracks {
            save_track(&mut tx, track, now).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Picks album years and images from what the scanner found, and
    /// deletes artists and albums left with no tracks (unless a playlist
    /// uses them). Run after a scan.
    pub async fn refresh_artwork(&self) -> Result<()> {
        let apart = self.get_setting(ALBUM_FOLDERS_KEY).await?.as_deref() != Some("0");
        let mut tx = self.write().await?;
        // Files without an album-artist tag are provisionally filed under
        // their first credited artist. Compare the tracks in each album
        // folder after the scan, then collect multi-artist albums together.
        type Untagged = (
            i64,
            String,
            String,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
        );
        let untagged: Vec<Untagged> = sqlx::query_as(
            "SELECT id, path, album, artist_id, album_id, year, genre FROM tracks
             WHERE album IS NOT NULL AND album_artist IS NULL AND removed_at IS NULL",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut groups: BTreeMap<(String, String), Vec<Untagged>> = BTreeMap::new();
        for row in untagged {
            let folder = row
                .1
                .rsplit_once(['/', '\\'])
                .map_or("", |(parent, _)| parent);
            groups
                .entry((folder.to_owned(), row.2.to_lowercase()))
                .or_default()
                .push(row);
        }
        for rows in groups.values() {
            let artists: BTreeSet<i64> = rows.iter().filter_map(|row| row.3).collect();
            let soundtrack = rows.iter().any(|row| {
                row.2.to_lowercase().contains("soundtrack")
                    || row.2.to_lowercase().contains("original motion picture")
                    || row
                        .6
                        .as_deref()
                        .is_some_and(|genre| genre.to_lowercase().contains("soundtrack"))
            });
            let collection = if soundtrack {
                Some("Soundtrack")
            } else if artists.len() >= 3 {
                Some("Various Artists")
            } else {
                None
            };
            for row in rows {
                let target_artist = if let Some(name) = collection {
                    Some(upsert_artist(&mut tx, name).await?)
                } else {
                    row.3
                };
                let Some(target_artist) = target_artist else {
                    continue;
                };
                let target_album = upsert_album(&mut tx, &row.2, target_artist, row.5).await?;
                if row.4 != Some(target_album) {
                    sqlx::query("UPDATE tracks SET album_id = ? WHERE id = ?")
                        .bind(target_album)
                        .bind(row.0)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        editions::sort_editions(&mut tx, apart).await?;
        // An album's year is the one most of its songs give, the earliest
        // on a tie, so a corrected or re-read song changes it. An album whose
        // songs give none keeps what it has.
        sqlx::query(
            "UPDATE albums SET year = coalesce(
               (SELECT t.year FROM tracks t
                WHERE t.album_id = albums.id AND t.removed_at IS NULL AND t.year IS NOT NULL
                GROUP BY t.year ORDER BY count(*) DESC, t.year LIMIT 1),
               albums.year)",
        )
        .execute(&mut *tx)
        .await?;
        // Albums: the first listed song's embedded cover, then the album
        // folder's image, then any song's artwork, then a cover found online.
        sqlx::query(
            "UPDATE albums SET art_hash = coalesce(
               (SELECT t.embedded_art FROM tracks t
                WHERE t.album_id = albums.id AND t.removed_at IS NULL
                ORDER BY t.disc_no IS NULL, t.disc_no, t.track_no IS NULL, t.track_no, t.path
                LIMIT 1),
               (SELECT t.folder_art FROM tracks t
                WHERE t.album_id = albums.id AND t.removed_at IS NULL AND t.folder_art IS NOT NULL
                ORDER BY t.path LIMIT 1),
               (SELECT t.art_hash FROM tracks t
                WHERE t.album_id = albums.id AND t.removed_at IS NULL AND t.art_hash IS NOT NULL
                ORDER BY t.disc_no, t.track_no, t.path LIMIT 1),
               albums.online_art_hash)",
        )
        .execute(&mut *tx)
        .await?;
        // Artists: an image in the artist's folder, then a photo looked up
        // online, then their first album's cover, then any song's artwork.
        sqlx::query(concat!(
            "UPDATE artists SET art_hash = coalesce(
               (SELECT t.artist_art FROM tracks t
                WHERE t.id IN ",
            artist_songs!("artists.id"),
            " AND t.removed_at IS NULL AND t.artist_art IS NOT NULL
                ORDER BY t.path LIMIT 1),
               artists.online_art_hash,
               (SELECT al.art_hash FROM albums al
                WHERE al.artist_id = artists.id AND al.art_hash IS NOT NULL
                ORDER BY al.year IS NULL, al.year, al.title LIMIT 1),
               (SELECT t.art_hash FROM track_artists ta JOIN tracks t ON t.id = ta.track_id
                WHERE ta.artist_id = artists.id AND t.removed_at IS NULL AND t.art_hash IS NOT NULL
                ORDER BY t.path LIMIT 1))"
        ))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM albums
             WHERE NOT EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = albums.id)
               AND NOT EXISTS (SELECT 1 FROM playlist_entries p
                               WHERE p.kind = 'album' AND p.ref_id = albums.id)",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "DELETE FROM artists
             WHERE NOT EXISTS (SELECT 1 FROM tracks t WHERE t.artist_id = artists.id)
               AND NOT EXISTS (SELECT 1 FROM track_artists ta WHERE ta.artist_id = artists.id)
               AND NOT EXISTS (SELECT 1 FROM albums al WHERE al.artist_id = artists.id)
               AND NOT EXISTS (SELECT 1 FROM playlist_entries p
                               WHERE p.kind = 'artist' AND p.ref_id = artists.id)",
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// What matching a moved file needs to know about these songs.
    pub async fn move_candidates(&self, ids: &[i64]) -> Result<Vec<MovedFile>> {
        Ok(sqlx::query_as(
            "SELECT id, path, title, artist, album_artist, duration_ms, size FROM tracks
             WHERE id IN (SELECT value FROM json_each(?)) AND linked = 0",
        )
        .bind(json_ids(ids))
        .fetch_all(&self.pool)
        .await?)
    }

    /// Every song in the library, for matching moved files.
    pub async fn present_move_files(&self) -> Result<Vec<MovedFile>> {
        Ok(sqlx::query_as(
            "SELECT id, path, title, artist, album_artist, duration_ms, size FROM tracks
             WHERE removed_at IS NULL AND linked = 0",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// A song's file moved: the song keeps its id (plays, hearts,
    /// playlists, lyrics, corrections) and its row takes the new path, which
    /// the scan then saves onto. False if the path is taken.
    pub async fn follow_moved_file(&self, id: i64, path: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE tracks SET path = ?1 WHERE id = ?2 AND linked = 0
               AND NOT EXISTS (SELECT 1 FROM tracks WHERE path = ?1)",
        )
        .bind(path)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn mark_removed(&self, ids: &[i64]) -> Result<()> {
        let mut tx = self.write().await?;
        let now = now_ms();
        for id in ids {
            sqlx::query("UPDATE tracks SET removed_at = ? WHERE id = ? AND removed_at IS NULL")
                .bind(now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

/// A measurement column's new value when a scan saves a song: kept while the
/// file is the same, DJINN's own tag writing is all that changed it, or its
/// sound is the same (another program, or a shared folder, changed its tags).
macro_rules! loudness_kept {
    ($column:literal) => {
        concat!(
            $column,
            " = CASE WHEN (tracks.size = excluded.size AND tracks.mtime = excluded.mtime)
                OR EXISTS (SELECT 1 FROM file_edits f WHERE f.path = excluded.path
                           AND f.size = excluded.size AND f.mtime = excluded.mtime
                           AND f.kind NOT IN ('replace', 'undo-replace'))
                OR (coalesce(tracks.audio_mark, '') <> ''
                    AND tracks.audio_mark IS excluded.audio_mark)
             THEN tracks.",
            $column,
            " END"
        )
    };
}

/// The scanned track with gaps filled from an applied identification, if
/// there's one for this file.
async fn fill_from_identification(
    tx: &mut Transaction<'_, Sqlite>,
    t: &ScannedTrack,
) -> Result<Option<ScannedTrack>> {
    type Row = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<String>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT ti.title, ti.artist, ti.album, ti.year, ti.genres FROM track_ids ti \
         JOIN tracks t ON t.id = ti.track_id WHERE t.path = ? AND ti.status = 'applied'",
    )
    .bind(&t.path)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((title, artist, album, year, genres)) = row else {
        return Ok(None);
    };
    let mut filled = t.clone();
    if filled.title.trim().is_empty() {
        if let Some(title) = title {
            filled.title = title;
        }
    }
    if filled.artist.is_none() {
        filled.artist = artist;
        filled.credits.clear();
    }
    if filled.album.is_none() {
        filled.album = album;
    }
    if filled.year.is_none() {
        filled.year = year;
    }
    if filled.genre.is_none() {
        filled.genre = genres.filter(|g| !g.is_empty());
    }
    Ok(Some(filled))
}

/// Saves one song (a scanned file, or a linked server's song) and returns
/// its id.
pub(crate) async fn save_track(
    tx: &mut Transaction<'_, Sqlite>,
    t: &ScannedTrack,
    now: i64,
) -> Result<i64> {
    // An applied identification fills in what the tags lack.
    let filled = fill_from_identification(tx, t).await?;
    let t = filled.as_ref().unwrap_or(t);
    // Tags, tag edits and identifications all come through here.
    let year = t.year.and_then(real_year);
    let credits: Vec<(&str, bool)> = if t.credits.is_empty() {
        t.artist
            .as_deref()
            .map(|a| (a, false))
            .into_iter()
            .collect()
    } else {
        t.credits.iter().map(|(n, f)| (n.as_str(), *f)).collect()
    };
    let mut credit_ids = Vec::with_capacity(credits.len());
    for (name, featured) in &credits {
        credit_ids.push((upsert_artist(tx, name).await?, *featured));
    }
    let artist_id = credit_ids.first().map(|&(id, _)| id);
    let album_id = match &t.album {
        Some(title) => {
            let album_artist = t
                .album_owner
                .as_deref()
                .or(t.album_artist.as_deref())
                .or(credits.first().map(|&(name, _)| name))
                .unwrap_or(UNKNOWN_ARTIST);
            let album_artist_id = upsert_artist(tx, album_artist).await?;
            Some(upsert_album(tx, title, album_artist_id, year).await?)
        }
        None => None,
    };
    let track_id: i64 =
        sqlx::query_scalar(concat!(
        "INSERT INTO tracks (path, size, mtime, duration_ms, title, artist, album, album_artist,
                             track_no, disc_no, year, genre, art_hash, sample_rate, channels,
                             codec, artist_id, album_id, added_at, embedded_art, folder_art,
                             artist_art, rg_track_gain, rg_track_peak, rg_album_gain,
                             rg_album_peak, audio_mark)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (path) DO UPDATE SET
            size = excluded.size, mtime = excluded.mtime, duration_ms = excluded.duration_ms,
            title = excluded.title, artist = excluded.artist, album = excluded.album,
            album_artist = excluded.album_artist, track_no = excluded.track_no,
            disc_no = excluded.disc_no, year = excluded.year, genre = excluded.genre,
            art_hash = excluded.art_hash, sample_rate = excluded.sample_rate,
            channels = excluded.channels, codec = excluded.codec,
            artist_id = excluded.artist_id, album_id = excluded.album_id, removed_at = NULL,
            embedded_art = excluded.embedded_art, folder_art = excluded.folder_art,
            artist_art = excluded.artist_art, rg_track_gain = excluded.rg_track_gain,
            rg_track_peak = excluded.rg_track_peak, rg_album_gain = excluded.rg_album_gain,
            rg_album_peak = excluded.rg_album_peak, audio_mark = excluded.audio_mark,
            -- A changed file gets measured again, unless only its tags
            -- changed (the `tracks_file_changed` trigger's rule).
"
        , loudness_kept!("loudness_lufs"), ", "
        , loudness_kept!("loudness_peak"), ", "
        , loudness_kept!("loudness_checked_at"), "
         RETURNING id",
    ))
        .bind(&t.path)
        .bind(t.size)
        .bind(t.mtime)
        .bind(t.duration_ms)
        .bind(&t.title)
        .bind(&t.artist)
        .bind(&t.album)
        .bind(&t.album_artist)
        .bind(t.track_no)
        .bind(t.disc_no)
        .bind(year)
        .bind(&t.genre)
        .bind(t.art_hash())
        .bind(t.sample_rate)
        .bind(t.channels)
        .bind(&t.codec)
        .bind(artist_id)
        .bind(album_id)
        .bind(now)
        .bind(&t.embedded_art)
        .bind(&t.folder_art)
        .bind(&t.artist_art)
        .bind(t.replay_gain.track_gain)
        .bind(t.replay_gain.track_peak)
        .bind(t.replay_gain.album_gain)
        .bind(t.replay_gain.album_peak)
        .bind(&t.audio_mark)
        .fetch_one(&mut **tx)
        .await?;
    // Whether its tags could be read this time.
    sqlx::query("DELETE FROM scan_problems WHERE path = ?")
        .bind(&t.path)
        .execute(&mut **tx)
        .await?;
    if let Some(problem) = &t.tag_problem {
        sqlx::query(
            "INSERT INTO scan_problems (path, kind, detail, noticed_at) VALUES (?, 'tags', ?, ?)",
        )
        .bind(&t.path)
        .bind(problem)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    // A file that changed gets another chance to play.
    sqlx::query(
        "DELETE FROM track_problems WHERE track_id = ? AND (size IS NOT ? OR mtime IS NOT ?)",
    )
    .bind(track_id)
    .bind(t.size)
    .bind(t.mtime)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM track_artists WHERE track_id = ?")
        .bind(track_id)
        .execute(&mut **tx)
        .await?;
    for (position, (artist, featured)) in credit_ids.iter().enumerate() {
        sqlx::query(
            "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position, featured)
             VALUES (?, ?, ?, ?)",
        )
        .bind(track_id)
        .bind(artist)
        .bind(i64::try_from(position).unwrap_or(i64::MAX))
        .bind(featured)
        .execute(&mut **tx)
        .await?;
    }
    Ok(track_id)
}

async fn upsert_artist(tx: &mut Transaction<'_, Sqlite>, name: &str) -> Result<i64> {
    // The no-op update makes RETURNING yield the existing row's id.
    let id = sqlx::query_scalar(
        "INSERT INTO artists (name) VALUES (?)
         ON CONFLICT (name) DO UPDATE SET name = artists.name
         RETURNING id",
    )
    .bind(name)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

async fn upsert_album(
    tx: &mut Transaction<'_, Sqlite>,
    title: &str,
    artist_id: i64,
    year: Option<i64>,
) -> Result<i64> {
    let id = sqlx::query_scalar(
        "INSERT INTO albums (title, artist_id, year) VALUES (?, ?, ?)
         ON CONFLICT (title, artist_id, edition) DO UPDATE SET year = coalesce(albums.year, excluded.year)
         RETURNING id",
    )
    .bind(title)
    .bind(artist_id)
    .bind(year)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}
