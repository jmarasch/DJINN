//! What DJINN measures in each song: loudness (for ReplayGain on files
//! without tags) and sound features (for smart playlists), from one pass.

use serde::Serialize;
use sqlx::FromRow;

use crate::{now_ms, Result, Store};

/// Everything needed to work out a track's ReplayGain.
#[derive(Clone, Debug, Default, PartialEq, FromRow)]
pub struct GainInfo {
    pub rg_track_gain: Option<f64>,
    pub rg_track_peak: Option<f64>,
    pub rg_album_gain: Option<f64>,
    pub rg_album_peak: Option<f64>,
    pub loudness_lufs: Option<f64>,
    pub loudness_peak: Option<f64>,
    /// Measured loudness of the whole album (from its measured tracks).
    #[sqlx(skip)]
    pub album_lufs: Option<f64>,
    #[sqlx(skip)]
    pub album_peak: Option<f64>,
}

/// One song's sound features.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundRow {
    pub track_id: i64,
    pub album_id: Option<i64>,
    /// Credited artists.
    pub artist_ids: Vec<i64>,
    pub title: String,
    pub features: Vec<f32>,
}

/// What search needs to know about a song to match descriptions like
/// "80s hair metal" or "chill house".
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct TrackFacts {
    pub id: i64,
    /// The song's year, else its album's.
    pub year: Option<i64>,
    /// Genre words: the song's chosen genre, its album's and its artists',
    /// comma separated, lowercase.
    pub genres: String,
    /// The song's chosen genre (`genre_sources::choose`), else its file's
    /// tag, the same way.
    pub own_genres: String,
    /// The album's chosen genres, in the source's order.
    pub album_genres: String,
    /// Times requested plus times played, anywhere.
    pub popularity: i64,
    pub album_id: Option<i64>,
    /// The album's title, to tell a greatest hits or a reissue.
    pub album: Option<String>,
}

/// An artist's genres, for similar artists.
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct ArtistGenres {
    pub id: i64,
    pub name: String,
    /// Comma separated, lowercase; empty if unknown.
    pub genres: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoudnessProgress {
    /// Songs whose loudness is known (from tags or measured).
    pub known: i64,
    /// Songs still to measure.
    pub waiting: i64,
    /// Songs whose sound has been analyzed.
    pub analyzed: i64,
    /// Analyzed songs with no loudness: silent, or files that won't play.
    pub unmeasured: i64,
}

/// A song still to analyze: never done with this version of the features or
/// the fingerprint, or its loudness was lost since.
macro_rules! to_analyze {
    () => {
        "(s.features_version IS NULL OR s.features_version < ?1 \
          OR s.print_version IS NULL OR s.print_version < ?2 \
          OR (t.loudness_checked_at IS NULL AND t.loudness_lufs IS NULL AND t.rg_track_gain IS NULL))"
    };
}

impl Store {
    /// Up to `limit` tracks to analyze: never analyzed with the current
    /// `version` of the features or `print_version` of the fingerprint.
    /// As (id, path).
    pub async fn tracks_to_analyze(
        &self,
        version: i64,
        print_version: i64,
        limit: i64,
    ) -> Result<Vec<(i64, String)>> {
        let rows = sqlx::query_as(concat!(
            "SELECT t.id, t.path FROM tracks t \
             LEFT JOIN track_sound s ON s.track_id = t.id \
             WHERE t.removed_at IS NULL AND t.linked = 0 AND ",
            to_analyze!(),
            " ORDER BY t.id LIMIT ?3"
        ))
        .bind(version)
        .bind(print_version)
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Records an analysis. `None`s mean there was nothing to measure, so
    /// the track isn't tried again until it changes.
    pub async fn save_analysis(
        &self,
        id: i64,
        version: i64,
        print_version: i64,
        loudness: Option<(f64, f64)>,
        features: Option<(&[f32], f32)>,
        print: Option<&[u32]>,
    ) -> Result<()> {
        let blob = features.map(|(values, _)| {
            values
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<u8>>()
        });
        let print = print.map(|values| {
            values
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<u8>>()
        });
        let mut tx = self.write().await?;
        sqlx::query(
            "UPDATE tracks SET loudness_lufs = ?, loudness_peak = ?, loudness_checked_at = ? \
             WHERE id = ?",
        )
        .bind(loudness.map(|l| l.0))
        .bind(loudness.map(|l| l.1))
        .bind(now_ms())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO track_sound (track_id, features, bpm, features_version, print, print_version) \
             SELECT id, ?, ?, ?, ?, ? FROM tracks WHERE id = ? \
             ON CONFLICT (track_id) DO UPDATE SET features = excluded.features, \
                bpm = excluded.bpm, features_version = excluded.features_version, \
                print = excluded.print, print_version = excluded.print_version",
        )
        .bind(blob)
        .bind(features.map(|(_, bpm)| bpm))
        .bind(version)
        .bind(print)
        .bind(print_version)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Every playable song's features, for the similarity index.
    pub async fn sound_rows(&self, version: i64) -> Result<Vec<SoundRow>> {
        // id, album, features, title, credited artist ids (comma separated).
        type Row = (i64, Option<i64>, Vec<u8>, String, String);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT t.id, t.album_id, s.features, t.title, \
                    coalesce((SELECT group_concat(ta.artist_id) FROM track_artists ta WHERE ta.track_id = t.id), '') \
             FROM track_sound s JOIN tracks t ON t.id = s.track_id \
             WHERE t.removed_at IS NULL AND s.features IS NOT NULL AND s.features_version = ?",
        )
        .bind(version)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(track_id, album_id, blob, title, artists)| SoundRow {
                track_id,
                album_id,
                title,
                artist_ids: artists.split(',').filter_map(|a| a.parse().ok()).collect(),
                features: blob
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect(),
            })
            .collect())
    }

    /// Up to `limit` songs the AI model hasn't listened to with `version`,
    /// as (id, path).
    pub async fn tracks_to_hear(&self, version: i64, limit: i64) -> Result<Vec<(i64, String)>> {
        let rows = sqlx::query_as(
            "SELECT t.id, t.path FROM tracks t \
             LEFT JOIN track_heard h ON h.track_id = t.id \
             WHERE t.removed_at IS NULL AND t.linked = 0 AND (h.version IS NULL OR h.version < ?) \
             ORDER BY t.id LIMIT ?",
        )
        .bind(version)
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Records what the AI model heard; `None` if there was nothing.
    pub async fn save_heard(&self, id: i64, version: i64, heard: Option<&[f32]>) -> Result<()> {
        let blob = heard.map(to_half);
        sqlx::query(
            "INSERT INTO track_heard (track_id, heard, version) \
             SELECT id, ?, ? FROM tracks WHERE id = ? \
             ON CONFLICT (track_id) DO UPDATE SET heard = excluded.heard, \
                version = excluded.version",
        )
        .bind(blob)
        .bind(version)
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Every playable song the AI model heard with `version`.
    pub async fn heard_rows(&self, version: i64) -> Result<Vec<(i64, Vec<f32>)>> {
        let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
            "SELECT t.id, h.heard FROM track_heard h JOIN tracks t ON t.id = h.track_id \
             WHERE t.removed_at IS NULL AND h.heard IS NOT NULL AND h.version = ?",
        )
        .bind(version)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, blob)| (id, from_half(&blob)))
            .collect())
    }

    /// (heard, waiting) song counts for the AI model's `version`.
    pub async fn heard_progress(&self, version: i64) -> Result<(i64, i64)> {
        let counts = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE h.version >= ?1), \
                    count(*) FILTER (WHERE h.version IS NULL OR h.version < ?1) \
             FROM tracks t LEFT JOIN track_heard h ON h.track_id = t.id \
             WHERE t.removed_at IS NULL AND t.linked = 0",
        )
        .bind(version)
        .fetch_one(self.pool())
        .await?;
        Ok(counts)
    }

    /// Times each song has been requested or played: by the jukebox, and by
    /// anyone on GO or a phone app, unless skipped early. Songs with none
    /// aren't listed.
    pub async fn song_popularity(&self) -> Result<std::collections::HashMap<i64, i64>> {
        let rows: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT track_id, sum(n) FROM (
                SELECT track_id, count(*) AS n FROM request_events GROUP BY track_id
                UNION ALL SELECT track_id, count(*) FROM play_events GROUP BY track_id
                UNION ALL SELECT track_id, count(*) FROM go_plays WHERE skipped = 0 GROUP BY track_id
             ) GROUP BY track_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// Facts about every playable song, for descriptive search. Genres come
    /// from tags and MusicBrainz, or only the song's own once corrected in
    /// the app.
    pub async fn track_facts(&self) -> Result<Vec<TrackFacts>> {
        let rows = sqlx::query_as(
            "SELECT t.id, coalesce(t.year, al.year) AS year, \
                    lower(CASE WHEN t.chosen_genre IS NOT NULL THEN t.chosen_genre \
                      WHEN EXISTS (SELECT 1 FROM tag_edits e \
                                            WHERE e.track_id = t.id AND e.genre IS NOT NULL) \
                      THEN t.genre \
                      ELSE coalesce(t.genre, '') || ',' || coalesce(al.genres, '') || ',' || \
                        coalesce((SELECT group_concat(ar.genres, ',') FROM track_artists ta \
                                  JOIN artists ar ON ar.id = ta.artist_id \
                                  WHERE ta.track_id = t.id AND ar.genres IS NOT NULL), '') \
                      END) AS genres, \
                    lower(coalesce(t.chosen_genre, t.genre, '')) AS own_genres, \
                    lower(CASE WHEN EXISTS (SELECT 1 FROM tag_edits e \
                                            WHERE e.track_id = t.id AND e.genre IS NOT NULL) \
                      THEN '' ELSE coalesce(al.genres, '') END) AS album_genres, \
                    t.album_id, al.title AS album, \
                    (SELECT count(*) FROM request_events r WHERE r.track_id = t.id) + \
                    (SELECT count(*) FROM play_events p WHERE p.track_id = t.id) + \
                    (SELECT count(*) FROM go_plays g WHERE g.track_id = t.id AND g.skipped = 0) AS popularity \
             FROM tracks t LEFT JOIN albums al ON al.id = t.album_id \
             WHERE t.removed_at IS NULL",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// (artist id, track id, featured) for each playable song an artist
    /// is on.
    pub async fn artist_tracks(&self) -> Result<Vec<(i64, i64, bool)>> {
        let rows = sqlx::query_as(
            "SELECT ta.artist_id, ta.track_id, ta.featured FROM track_artists ta \
             JOIN tracks t ON t.id = ta.track_id \
             WHERE t.removed_at IS NULL",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Every artist with playable songs and their genres: from MusicBrainz,
    /// with genres corrected on songs they lead in place of those for the
    /// corrected songs.
    pub async fn artist_genres(&self) -> Result<Vec<ArtistGenres>> {
        let rows = sqlx::query_as(
            "SELECT ar.id, ar.name, lower(CASE \
                WHEN EXISTS (SELECT 1 FROM track_artists ta JOIN tag_edits e ON e.track_id = ta.track_id \
                             WHERE ta.artist_id = ar.id AND NOT ta.featured AND e.genre IS NOT NULL) \
                THEN coalesce((SELECT group_concat(t.genre, ',') FROM track_artists ta \
                               JOIN tracks t ON t.id = ta.track_id JOIN tag_edits e ON e.track_id = t.id \
                               WHERE ta.artist_id = ar.id AND NOT ta.featured AND e.genre IS NOT NULL \
                                 AND t.removed_at IS NULL), '') || ',' || \
                  CASE WHEN EXISTS (SELECT 1 FROM track_artists ta JOIN tracks t ON t.id = ta.track_id \
                                    WHERE ta.artist_id = ar.id AND NOT ta.featured AND t.removed_at IS NULL \
                                      AND NOT EXISTS (SELECT 1 FROM tag_edits e \
                                                      WHERE e.track_id = t.id AND e.genre IS NOT NULL)) \
                       THEN coalesce(ar.genres, '') ELSE '' END \
                ELSE coalesce(ar.genres, '') END) AS genres FROM artists ar \
             WHERE EXISTS (SELECT 1 FROM track_artists ta JOIN tracks t ON t.id = ta.track_id \
                           WHERE ta.artist_id = ar.id AND t.removed_at IS NULL)",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// How far measuring has got, `version` being the current features
    /// version.
    pub async fn loudness_progress(
        &self,
        version: i64,
        print_version: i64,
    ) -> Result<LoudnessProgress> {
        let (known, waiting, analyzed, unmeasured): (i64, i64, i64, i64) = sqlx::query_as(concat!(
            "SELECT \
                count(*) FILTER (WHERE t.rg_track_gain IS NOT NULL OR t.loudness_lufs IS NOT NULL), \
                count(*) FILTER (WHERE ",
            to_analyze!(),
            "), count(*) FILTER (WHERE NOT ",
            to_analyze!(),
            "), count(*) FILTER (WHERE t.rg_track_gain IS NULL AND t.loudness_lufs IS NULL AND NOT ",
            to_analyze!(),
            ") FROM tracks t LEFT JOIN track_sound s ON s.track_id = t.id \
             WHERE t.removed_at IS NULL AND t.linked = 0"
        ))
        .bind(version)
        .bind(print_version)
        .fetch_one(self.pool())
        .await?;
        Ok(LoudnessProgress {
            known,
            waiting,
            analyzed,
            unmeasured,
        })
    }

    pub async fn gain_info(&self, id: i64) -> Result<Option<GainInfo>> {
        let info: Option<GainInfo> = sqlx::query_as(
            "SELECT rg_track_gain, rg_track_peak, rg_album_gain, rg_album_peak, \
                    loudness_lufs, loudness_peak \
             FROM tracks WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        let Some(mut info) = info else {
            return Ok(None);
        };
        let album: Vec<(f64, Option<f64>, Option<i64>)> = sqlx::query_as(
            "SELECT t.loudness_lufs, t.loudness_peak, t.duration_ms FROM tracks t \
             JOIN tracks me ON me.id = ? AND me.album_id = t.album_id \
             WHERE t.removed_at IS NULL AND t.loudness_lufs IS NOT NULL",
        )
        .bind(id)
        .fetch_all(self.pool())
        .await?;
        // Loudness adds up as energy, weighted by how long each track is.
        let (energy, weight) = album.iter().fold((0.0, 0.0), |(e, w), (lufs, _, ms)| {
            let secs = ms.map_or(1.0, |ms| (ms as f64 / 1000.0).max(1.0));
            (e + secs * 10f64.powf(lufs / 10.0), w + secs)
        });
        if weight > 0.0 {
            info.album_lufs = Some(10.0 * (energy / weight).log10());
            info.album_peak = album.iter().filter_map(|a| a.1).reduce(f64::max);
        }
        Ok(Some(info))
    }
}

/// What the AI heard, stored at half precision: plenty for comparing
/// songs, at half the room.
pub(crate) fn to_half(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|x| half::f16::from_f32(*x).to_le_bytes())
        .collect()
}

pub(crate) fn from_half(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<2>()
        .0
        .iter()
        .map(|b| half::f16::from_le_bytes(*b).to_f32())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScannedTrack;

    fn track(path: &str, ms: i64) -> ScannedTrack {
        ScannedTrack {
            path: path.to_owned(),
            size: 1,
            mtime: 1,
            title: path.to_owned(),
            artist: Some("A".into()),
            album: Some("Album".into()),
            duration_ms: Some(ms),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn analysis_is_stored_and_redone_when_files_change() {
        let store = Store::open_in_memory().await.unwrap();
        let mut tagged = track("/m/tagged.flac", 60_000);
        tagged.replay_gain.track_gain = Some(-5.0);
        store
            .save_scanned(&[
                track("/m/a.flac", 60_000),
                track("/m/b.flac", 60_000),
                tagged,
            ])
            .await
            .unwrap();
        let todo = store.tracks_to_analyze(1, 1, 10).await.unwrap();
        assert_eq!(todo.len(), 3, "every song gets analyzed");
        assert_eq!(
            store.loudness_progress(1, 1).await.unwrap(),
            LoudnessProgress {
                known: 1,
                waiting: 3,
                analyzed: 0,
                unmeasured: 0
            }
        );

        let features = [0.5f32, -1.25, 3.0];
        store
            .save_analysis(
                todo[0].0,
                1,
                1,
                Some((-10.0, 0.9)),
                Some((&features, 128.0)),
                None,
            )
            .await
            .unwrap();
        store
            .save_analysis(todo[1].0, 1, 1, Some((-10.0, 0.7)), None, None)
            .await
            .unwrap();
        store
            .save_analysis(todo[2].0, 1, 1, None, None, None)
            .await
            .unwrap();
        assert!(store.tracks_to_analyze(1, 1, 10).await.unwrap().is_empty());
        assert_eq!(
            store.tracks_to_analyze(2, 1, 10).await.unwrap().len(),
            3,
            "a new version redoes all"
        );

        let info = store.gain_info(todo[0].0).await.unwrap().unwrap();
        assert_eq!(info.loudness_lufs, Some(-10.0));
        let album = info.album_lufs.unwrap();
        assert!((album + 10.0).abs() < 1e-9, "album {album}");
        assert_eq!(info.album_peak, Some(0.9));

        let rows = store.sound_rows(1).await.unwrap();
        assert_eq!(rows.len(), 1, "only songs with features");
        assert_eq!(rows[0].features, features);
        assert_eq!(rows[0].artist_ids.len(), 1);

        // What the AI heard is kept, and redone with the file too.
        store
            .save_heard(todo[0].0, 1, Some(&[0.5, 0.75]))
            .await
            .unwrap();
        assert_eq!(
            store.heard_rows(1).await.unwrap(),
            [(todo[0].0, vec![0.5, 0.75])]
        );
        assert_eq!(store.heard_progress(1).await.unwrap(), (1, 2));

        // A changed file is analyzed again.
        let mut changed = track("/m/a.flac", 60_000);
        changed.mtime = 2;
        store.save_scanned(&[changed]).await.unwrap();
        assert_eq!(store.tracks_to_analyze(1, 1, 10).await.unwrap().len(), 1);
        assert_eq!(store.tracks_to_hear(1, 10).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn retagging_keeps_the_loudness_and_lost_loudness_is_measured_again() {
        let store = Store::open_in_memory().await.unwrap();
        store
            .save_scanned(&[track("/m/a.flac", 60_000)])
            .await
            .unwrap();
        let id = store.tracks_to_analyze(1, 1, 1).await.unwrap()[0].0;
        store
            .save_analysis(id, 1, 1, Some((-10.0, 0.9)), Some((&[0.5], 128.0)), None)
            .await
            .unwrap();
        // DJINN writes new tags: another size and date, the same sound.
        let mut retagged = track("/m/a.flac", 60_000);
        (retagged.size, retagged.mtime) = (77, 9);
        store
            .record_file_edit(&crate::NewFileEdit {
                batch: 1,
                track_id: Some(id),
                path: "/m/a.flac",
                kind: "tags",
                before: "{}",
                after: "{}",
                size: 77,
                mtime: 9,
                made_by: None,
            })
            .await
            .unwrap();
        store.save_scanned(&[retagged]).await.unwrap();
        assert!(store.tracks_to_analyze(1, 1, 1).await.unwrap().is_empty());
        let info = store.gain_info(id).await.unwrap().unwrap();
        assert_eq!(info.loudness_lufs, Some(-10.0));

        // Lost by an older DJINN: measured again although it's analyzed.
        sqlx::query("UPDATE tracks SET loudness_lufs = NULL, loudness_checked_at = NULL")
            .execute(store.pool())
            .await
            .unwrap();
        assert_eq!(store.tracks_to_analyze(1, 1, 1).await.unwrap().len(), 1);
        // A silent song is done, and counted as not measured.
        store
            .save_analysis(id, 1, 1, None, None, None)
            .await
            .unwrap();
        let progress = store.loudness_progress(1, 1).await.unwrap();
        assert_eq!((progress.waiting, progress.unmeasured), (0, 1));
    }

    #[test]
    fn half_precision_keeps_what_comparing_needs() {
        let values = [0.123_456_f32, -0.031_25, 0.0, 0.999];
        let blob = to_half(&values);
        assert_eq!(blob.len(), values.len() * 2, "half the room");
        for (back, was) in from_half(&blob).iter().zip(values) {
            assert!((back - was).abs() < 1e-3, "{back} vs {was}");
        }
    }

    #[tokio::test]
    async fn full_precision_rows_are_halved_once_at_start() {
        let path = std::env::temp_dir().join(format!("djinn-halve-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let id = {
            let store = Store::open(&path).await.unwrap();
            store
                .save_scanned(&[track("/m/a.flac", 60_000)])
                .await
                .unwrap();
            let id = store.tracks_to_hear(1, 1).await.unwrap()[0].0;
            // As migration 52 leaves a row from before it.
            let full: Vec<u8> = [0.25_f32, -0.5]
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect();
            sqlx::query("INSERT INTO track_heard (track_id, heard, version) VALUES (?, ?, 1)")
                .bind(id)
                .bind(full)
                .execute(store.pool())
                .await
                .unwrap();
            store.set_setting(crate::HEARD_TO_HALF, "1").await.unwrap();
            store.close().await;
            id
        };
        let store = Store::open(&path).await.unwrap();
        assert_eq!(store.heard_rows(1).await.unwrap(), [(id, vec![0.25, -0.5])]);
        assert_eq!(store.get_setting(crate::HEARD_TO_HALF).await.unwrap(), None);
        store.close().await;
        let _ = std::fs::remove_file(&path);
    }
}
