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
    /// When its lyrics last changed, and the versions of its sound analysis,
    /// fingerprint and what the AI heard: these change the song's version,
    /// so the other side fetches them again (`LinkedExtras`).
    #[serde(default)]
    pub lyrics_at: Option<i64>,
    #[serde(default)]
    pub sound_v: Option<i64>,
    #[serde(default)]
    pub print_v: Option<i64>,
    #[serde(default)]
    pub heard_v: Option<i64>,
}

/// A song's lyrics, sound analysis and what the AI heard, as stored, for a
/// linked server. Binary columns go as hex.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkedExtras {
    pub id: i64,
    pub lyrics: Option<LinkedLyrics>,
    pub sound: Option<LinkedSound>,
    pub heard: Option<LinkedHeard>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, FromRow)]
pub struct LinkedLyrics {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
    pub source: String,
    pub ai: i64,
    pub ai_model: Option<String>,
    pub ai_match: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkedSound {
    #[serde(default, with = "hex_bytes")]
    pub features: Option<Vec<u8>>,
    pub features_version: Option<i64>,
    pub bpm: Option<f64>,
    #[serde(default, with = "hex_bytes")]
    pub print: Option<Vec<u8>>,
    pub print_version: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkedHeard {
    #[serde(default, with = "hex_bytes")]
    pub heard: Option<Vec<u8>>,
    pub version: i64,
}

/// Optional bytes as a hex string in JSON.
mod hex_bytes {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &Option<Vec<u8>>, out: S) -> Result<S::Ok, S::Error> {
        match bytes {
            Some(b) => {
                out.serialize_some(&b.iter().map(|x| format!("{x:02x}")).collect::<String>())
            }
            None => out.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Vec<u8>>, D::Error> {
        let Some(text) = Option::<String>::deserialize(input)? else {
            return Ok(None);
        };
        if !text.len().is_multiple_of(2) {
            return Err(serde::de::Error::custom("odd hex length"));
        }
        (0..text.len())
            .step_by(2)
            .map(|i| {
                text.get(i..i + 2)
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                    .ok_or_else(|| serde::de::Error::custom("not hex"))
            })
            .collect::<Result<Vec<u8>, _>>()
            .map(Some)
    }
}

/// A linked song for the copy check.
#[derive(Clone, Debug)]
pub struct LinkedFacts {
    pub song: crate::SongFacts,
    pub server_id: String,
    /// A copy of its file is kept here, so it plays while its server is away.
    pub kept: bool,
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
                    t.loudness_lufs, t.loudness_peak,
                    (SELECT l.updated_at FROM lyrics l WHERE l.track_id = t.id) AS lyrics_at,
                    (SELECT s.features_version FROM track_sound s WHERE s.track_id = t.id) AS sound_v,
                    (SELECT s.print_version FROM track_sound s WHERE s.track_id = t.id) AS print_v,
                    (SELECT h.version FROM track_heard h WHERE h.track_id = t.id) AS heard_v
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
        let (version, measured, lyrics, sound, heard): (i64, Option<i64>, Option<i64>, f64, f64) =
            sqlx::query_as(
                "SELECT (SELECT version FROM browse_version),
                        (SELECT max(loudness_checked_at) FROM tracks WHERE linked = 0),
                        (SELECT max(updated_at) FROM lyrics),
                        (SELECT total(features_version) + total(print_version) FROM track_sound),
                        (SELECT total(version) FROM track_heard)",
            )
            .fetch_one(&self.pool)
            .await?;
        Ok(format!(
            "{version}.{}.{}.{sound}.{heard}",
            measured.unwrap_or(0),
            lyrics.unwrap_or(0)
        ))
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

    /// Linked songs that may be copies of the library's own or of another
    /// linked server's: every one shown or hidden as a copy, for the copy
    /// check, with its server and whether a copy of the file is kept here.
    pub async fn linked_song_facts(&self) -> Result<Vec<LinkedFacts>> {
        type Row = (
            i64,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            String,
            bool,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT t.id, t.path, t.title, t.artist, t.album_artist, t.duration_ms,
                    lt.server_id, lt.copy_path IS NOT NULL
             FROM linked_tracks lt JOIN tracks t ON t.id = lt.track_id
             WHERE lt.hidden IN ('', 'same')
             ORDER BY t.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, path, title, artist, album_artist, duration_ms, server_id, kept)| {
                    LinkedFacts {
                        song: crate::SongFacts {
                            id,
                            path,
                            title,
                            artist,
                            album_artist,
                            duration_ms,
                        },
                        server_id,
                        kept,
                    }
                },
            )
            .collect())
    }

    /// Sets which linked songs are copies of another song (linked song,
    /// the library's own song or another server's): those hide, and ones
    /// no longer copies show, or count as away if their server is in
    /// `away` and no copy of the file is kept.
    pub async fn set_linked_copies(&self, copies: &[(i64, i64)], away: &[String]) -> Result<u64> {
        let mut tx = self.write().await?;
        let ids = crate::library::json_ids(&copies.iter().map(|c| c.0).collect::<Vec<_>>());
        let away = format!(
            "[{}]",
            away.iter()
                .map(|s| format!("\"{}\"", s.replace(['"', '\\'], "")))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut changed = sqlx::query(
            "UPDATE linked_tracks
             SET hidden = CASE WHEN copy_path IS NULL
                                AND server_id IN (SELECT value FROM json_each(?2))
                           THEN 'away' ELSE '' END,
                 same_as = NULL
             WHERE hidden = 'same' AND track_id NOT IN (SELECT value FROM json_each(?1))",
        )
        .bind(ids)
        .bind(away)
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

    /// Lyrics, sound analysis and what the AI heard of these songs (the
    /// library's own), for a linked server.
    pub async fn extras_for_link(&self, ids: &[i64]) -> Result<Vec<LinkedExtras>> {
        let list = crate::library::json_ids(ids);
        type LyricsRow = (
            i64,
            Option<String>,
            Option<String>,
            bool,
            String,
            i64,
            Option<String>,
            Option<i64>,
        );
        let lyrics: Vec<LyricsRow> =
            sqlx::query_as(
                "SELECT l.track_id, l.synced, l.plain, l.instrumental, l.source, l.ai, l.ai_model, l.ai_match
                 FROM lyrics l JOIN tracks t ON t.id = l.track_id
                 WHERE t.linked = 0 AND l.track_id IN (SELECT value FROM json_each(?))",
            )
            .bind(&list)
            .fetch_all(&self.pool)
            .await?;
        type SoundRow = (
            i64,
            Option<Vec<u8>>,
            Option<i64>,
            Option<f64>,
            Option<Vec<u8>>,
            Option<i64>,
        );
        let sound: Vec<SoundRow> = sqlx::query_as(
            "SELECT s.track_id, s.features, s.features_version, s.bpm, s.print, s.print_version
             FROM track_sound s JOIN tracks t ON t.id = s.track_id
             WHERE t.linked = 0 AND s.track_id IN (SELECT value FROM json_each(?))",
        )
        .bind(&list)
        .fetch_all(&self.pool)
        .await?;
        let heard: Vec<(i64, Option<Vec<u8>>, i64)> = sqlx::query_as(
            "SELECT h.track_id, h.heard, h.version
             FROM track_heard h JOIN tracks t ON t.id = h.track_id
             WHERE t.linked = 0 AND h.track_id IN (SELECT value FROM json_each(?))",
        )
        .bind(&list)
        .fetch_all(&self.pool)
        .await?;
        let mut out: Vec<LinkedExtras> = ids
            .iter()
            .map(|&id| LinkedExtras {
                id,
                ..LinkedExtras::default()
            })
            .collect();
        let slot = |out: &mut Vec<LinkedExtras>, id: i64| out.iter().position(|e| e.id == id);
        for (id, synced, plain, instrumental, source, ai, ai_model, ai_match) in lyrics {
            if let Some(i) = slot(&mut out, id) {
                out[i].lyrics = Some(LinkedLyrics {
                    synced,
                    plain,
                    instrumental,
                    source,
                    ai,
                    ai_model,
                    ai_match,
                });
            }
        }
        for (id, features, features_version, bpm, print, print_version) in sound {
            if let Some(i) = slot(&mut out, id) {
                out[i].sound = Some(LinkedSound {
                    features,
                    features_version,
                    bpm,
                    print,
                    print_version,
                });
            }
        }
        for (id, heard, version) in heard {
            if let Some(i) = slot(&mut out, id) {
                out[i].heard = Some(LinkedHeard { heard, version });
            }
        }
        Ok(out)
    }

    /// Saves a linked server's lyrics, sound analysis and AI hearing for its
    /// songs here (by their ids), replacing what was kept. A song with none
    /// of one kind loses this side's copy of it.
    pub async fn save_linked_extras(&self, server_id: &str, extras: &[LinkedExtras]) -> Result<()> {
        const SOURCES: [&str; 6] = ["lrc", "file", "lrclib", "bulk", "edited", "none"];
        let mut tx = self.write().await?;
        let now = now_ms();
        for extra in extras {
            let track: Option<i64> = sqlx::query_scalar(
                "SELECT track_id FROM linked_tracks WHERE server_id = ? AND their_id = ?",
            )
            .bind(server_id)
            .bind(extra.id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(track) = track else { continue };
            match &extra.lyrics {
                Some(l) => {
                    let source = if SOURCES.contains(&l.source.as_str()) {
                        l.source.as_str()
                    } else {
                        "bulk"
                    };
                    sqlx::query(
                        "INSERT INTO lyrics (track_id, synced, plain, instrumental, source, updated_at,
                                             ai, ai_model, ai_match)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                         ON CONFLICT (track_id) DO UPDATE SET synced = excluded.synced,
                            plain = excluded.plain, instrumental = excluded.instrumental,
                            source = excluded.source, updated_at = excluded.updated_at,
                            ai = excluded.ai, ai_model = excluded.ai_model, ai_match = excluded.ai_match",
                    )
                    .bind(track)
                    .bind(&l.synced)
                    .bind(&l.plain)
                    .bind(l.instrumental)
                    .bind(source)
                    .bind(now)
                    .bind(l.ai.clamp(0, 2))
                    .bind(&l.ai_model)
                    .bind(l.ai_match)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM lyrics WHERE track_id = ?")
                        .bind(track)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            match &extra.sound {
                Some(s) => {
                    sqlx::query(
                        "INSERT INTO track_sound (track_id, features, features_version, bpm, print, print_version)
                         VALUES (?, ?, ?, ?, ?, ?)
                         ON CONFLICT (track_id) DO UPDATE SET features = excluded.features,
                            features_version = excluded.features_version, bpm = excluded.bpm,
                            print = excluded.print, print_version = excluded.print_version",
                    )
                    .bind(track)
                    .bind(&s.features)
                    .bind(s.features_version)
                    .bind(s.bpm)
                    .bind(&s.print)
                    .bind(s.print_version)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM track_sound WHERE track_id = ?")
                        .bind(track)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            match &extra.heard {
                Some(h) => {
                    sqlx::query(
                        "INSERT INTO track_heard (track_id, heard, version) VALUES (?, ?, ?)
                         ON CONFLICT (track_id) DO UPDATE SET heard = excluded.heard, version = excluded.version",
                    )
                    .bind(track)
                    .bind(&h.heard)
                    .bind(h.version)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM track_heard WHERE track_id = ?")
                        .bind(track)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        tx.commit().await?;
        Ok(())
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
        store.set_linked_copies(&[(id, 1)], &[]).await.unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own"]);
        // Saving it again (changed there) keeps it hidden as a copy.
        store
            .save_linked_songs("srv", &[linked(1, "Theirs")])
            .await
            .unwrap();
        assert_eq!(shown(&store).await, ["Other", "Own"]);
        store.set_linked_copies(&[], &[]).await.unwrap();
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
