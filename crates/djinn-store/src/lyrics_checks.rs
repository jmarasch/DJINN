//! Checking lyrics people wrote against what the lyrics listener hears: the
//! signs in each text, the queue of songs to listen to, and the verdicts.
//! New words on a song drop its row (a trigger in migration 93), keeping
//! only which signs it had and whether it was wrong, to learn from.

use serde::Serialize;
use sqlx::FromRow;

use crate::{now_ms, AiHeld, AiJob, Result, Store};

/// Failed this many times, a song isn't tried again until asked for.
const ATTEMPTS: i64 = 3;

/// A song's lyrics, to look for signs in.
#[derive(Clone, Debug, FromRow)]
pub struct LyricsText {
    pub track_id: i64,
    pub title: String,
    pub plain: String,
    pub synced: Option<String>,
    pub duration_ms: Option<i64>,
}

/// What the listener's hearing said about a song's lyrics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckedLyrics<'a> {
    pub verdict: &'a str,
    pub shared_pct: i64,
    pub lyric_words: i64,
    pub heard_words: i64,
    pub sure_pct: Option<i64>,
    pub language: Option<&'a str>,
    pub heard: &'a str,
    pub model: Option<&'a str>,
}

/// A song's check, for the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct LyricsCheck {
    pub track_id: i64,
    pub signs: String,
    pub chance: i64,
    pub asked: bool,
    pub status: String,
    pub error: Option<String>,
    pub verdict: Option<String>,
    pub shared_pct: Option<i64>,
    pub lyric_words: Option<i64>,
    pub heard_words: Option<i64>,
    pub sure_pct: Option<i64>,
    pub language: Option<String>,
    pub heard: Option<String>,
    pub model: Option<String>,
    pub checked_at: Option<i64>,
    pub reviewed: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, FromRow)]
pub struct LyricsCheckCounts {
    /// Songs with lyrics a person wrote.
    pub total: i64,
    pub right: i64,
    pub wrong: i64,
    pub no_singing: i64,
    pub unsure: i64,
    pub failed: i64,
    /// Not listened to yet, with something odd about the text.
    pub odd: i64,
    /// Not listened to yet, in all.
    pub waiting: i64,
}

/// What was said of a song's lyrics, and the lyrics.
#[derive(Clone, Debug, FromRow)]
pub struct SaidLyrics {
    pub track_id: i64,
    /// "right", "wrong", or nothing certain.
    pub said: Option<String>,
    pub source: String,
    pub plain: Option<String>,
    pub synced: Option<String>,
}

/// A song for the report whose lyrics are right.
#[derive(Clone, Debug, FromRow)]
pub struct RightLyrics {
    pub track_id: i64,
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    pub plain: String,
}

/// A song for the report of wrong lyrics.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct WrongLyrics {
    pub track_id: i64,
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<i64>,
    /// Where the lyrics came from (lrc, file, lrclib, bulk, edited).
    pub source: String,
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub signs: String,
    pub verdict: Option<String>,
    pub reviewed: Option<String>,
    pub shared_pct: Option<i64>,
    pub lyric_words: Option<i64>,
    pub heard_words: Option<i64>,
    pub sure_pct: Option<i64>,
    pub language: Option<String>,
    pub heard: Option<String>,
}

// Lyrics a person wrote, on a song in this library.
macro_rules! written {
    () => {
        "FROM lyrics l JOIN tracks t ON t.id = l.track_id
         WHERE l.ai = 0 AND l.instrumental = 0 AND l.plain IS NOT NULL
           AND t.removed_at IS NULL AND t.linked = 0"
    };
}
macro_rules! job_columns {
    () => {
        "SELECT t.id AS track_id, 'verify' AS kind, t.artist, t.title, t.album, t.duration_ms,
                t.codec, NULL AS plain
         FROM lyrics_checks c JOIN tracks t ON t.id = c.track_id JOIN lyrics l ON l.track_id = c.track_id
         WHERE l.ai = 0 AND l.plain IS NOT NULL AND t.removed_at IS NULL AND t.linked = 0
           AND t.duration_ms >= 10000 AND t.duration_ms <= 1800000
           AND c.verdict IS NULL AND (c.reviewed IS NULL OR c.asked = 1) AND c.attempts < ?1
           AND (c.status IN ('new', 'failed') OR (c.status = 'working' AND c.taken_at <= ?2))
           AND (c.asked = 1 OR (?3 AND (c.chance > 0 OR NOT ?4)))"
    };
}

impl Store {
    /// Whether any lyrics haven't been looked at for signs yet.
    pub async fn lyrics_without_signs(&self) -> Result<bool> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 ",
            written!(),
            " AND NOT EXISTS (SELECT 1 FROM lyrics_checks c WHERE c.track_id = l.track_id))"
        ))
        .fetch_one(&self.pool)
        .await?)
    }

    /// Every song's written lyrics, a page at a time by song id.
    pub async fn lyrics_texts(&self, after: i64, limit: i64) -> Result<Vec<LyricsText>> {
        Ok(sqlx::query_as(concat!(
            "SELECT t.id AS track_id, t.title, l.plain, l.synced, t.duration_ms ",
            written!(),
            " AND l.track_id > ? ORDER BY l.track_id LIMIT ?"
        ))
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Keeps each song's signs and the chance they give it.
    pub async fn save_lyrics_signs(&self, songs: &[(i64, String, i64)]) -> Result<()> {
        let mut tx = self.write().await?;
        for (id, signs, chance) in songs {
            sqlx::query(
                "INSERT INTO lyrics_checks (track_id, signs, chance)
                 SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM lyrics WHERE track_id = ?1)
                 ON CONFLICT (track_id) DO UPDATE SET signs = excluded.signs, chance = excluded.chance
                 WHERE signs <> excluded.signs OR chance <> excluded.chance",
            )
            .bind(id)
            .bind(signs)
            .bind(chance)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Gives every song with exactly these signs a new chance.
    pub async fn set_signs_chance(&self, signs: &str, chance: i64) -> Result<()> {
        sqlx::query("UPDATE lyrics_checks SET chance = ?2 WHERE signs = ?1 AND chance <> ?2")
            .bind(signs)
            .bind(chance)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// How the songs listened to came out, for each set of signs: (signs,
    /// not listened to yet, right or wrong, wrong). Verdicts on lyrics since
    /// replaced count too.
    pub async fn lyrics_sign_counts(&self) -> Result<Vec<(String, i64, i64, i64)>> {
        Ok(sqlx::query_as(
            "SELECT signs, sum(waiting), sum(checked), sum(wrong) FROM (
                 SELECT signs, verdict IS NULL AND reviewed IS NULL AS waiting,
                        coalesce(coalesce(reviewed, verdict) IN ('right', 'wrong'), 0) AS checked,
                        coalesce(coalesce(reviewed, verdict) = 'wrong', 0) AS wrong
                 FROM lyrics_checks
                 UNION ALL SELECT signs, 0, 1, wrong FROM lyrics_check_log)
             GROUP BY signs",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// The next song for `worker` to listen to: ones an admin asked for,
    /// then (`background`) the likeliest wrong first; `odd_only` leaves out
    /// songs with nothing odd about their text.
    pub async fn claim_lyrics_check(
        &self,
        worker: &str,
        background: bool,
        odd_only: bool,
        lease_ms: i64,
    ) -> Result<Option<AiJob>> {
        let now = now_ms();
        let mut tx = self.write().await?;
        // Equal chances go in a shuffled order, so what's learned early is
        // about the whole library and not the first artists.
        let job: Option<AiJob> = sqlx::query_as(concat!(
            job_columns!(),
            " ORDER BY c.asked DESC, c.chance DESC, (c.track_id * 7919) % 100003 LIMIT 1"
        ))
        .bind(ATTEMPTS)
        .bind(now - lease_ms)
        .bind(background)
        .bind(odd_only)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(job) = &job {
            sqlx::query(
                "UPDATE lyrics_checks SET status = 'working', worker = ?, taken_at = ?,
                        attempts = attempts + 1, error = NULL WHERE track_id = ?",
            )
            .bind(worker)
            .bind(now)
            .bind(job.track_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(job)
    }

    /// Whether [`Store::claim_lyrics_check`] would find a song.
    pub async fn lyrics_checks_waiting(
        &self,
        background: bool,
        odd_only: bool,
        lease_ms: i64,
    ) -> Result<bool> {
        Ok(
            sqlx::query_scalar(concat!("SELECT EXISTS (", job_columns!(), ")"))
                .bind(ATTEMPTS)
                .bind(now_ms() - lease_ms)
                .bind(background)
                .bind(odd_only)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Songs being listened to for a check, taken after `since`.
    pub async fn lyrics_checks_held(&self, since: i64) -> Result<Vec<AiHeld>> {
        Ok(sqlx::query_as(
            "SELECT c.worker, c.track_id, 'verify' AS kind, t.artist, t.title, c.taken_at
             FROM lyrics_checks c JOIN tracks t ON t.id = c.track_id
             WHERE c.status = 'working' AND c.worker IS NOT NULL AND c.taken_at > ?
             ORDER BY c.taken_at",
        )
        .bind(since)
        .fetch_all(&self.pool)
        .await?)
    }

    /// The worker holding a song for a check.
    pub async fn lyrics_check_holder(&self, track_id: i64) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT worker FROM lyrics_checks
             WHERE track_id = ? AND status = 'working' AND worker IS NOT NULL",
        )
        .bind(track_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Keeps what a listen said.
    pub async fn save_lyrics_check(&self, track_id: i64, found: &CheckedLyrics<'_>) -> Result<()> {
        sqlx::query(
            "UPDATE lyrics_checks SET status = 'done', asked = 0, error = NULL, verdict = ?,
                    shared_pct = ?, lyric_words = ?, heard_words = ?, sure_pct = ?, language = ?,
                    heard = ?, model = ?, checked_at = ?
             WHERE track_id = ?",
        )
        .bind(found.verdict)
        .bind(found.shared_pct)
        .bind(found.lyric_words)
        .bind(found.heard_words)
        .bind(found.sure_pct)
        .bind(found.language)
        .bind(found.heard)
        .bind(found.model)
        .bind(now_ms())
        .bind(track_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A listen that failed; the song is tried again a couple of times.
    pub async fn fail_lyrics_check(&self, track_id: i64, error: &str) -> Result<()> {
        sqlx::query("UPDATE lyrics_checks SET status = 'failed', error = ? WHERE track_id = ?")
            .bind(error)
            .bind(track_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Puts songs at the front of the queue, forgetting any earlier listen.
    /// How many have lyrics to check.
    pub async fn ask_lyrics_checks(&self, ids: &[i64]) -> Result<u64> {
        Ok(sqlx::query(concat!(
            "INSERT INTO lyrics_checks (track_id, asked) SELECT l.track_id, 1 ",
            written!(),
            " AND l.track_id IN (SELECT value FROM json_each(?))
             ON CONFLICT (track_id) DO UPDATE SET asked = 1, status = 'new', attempts = 0,
                 error = NULL, verdict = NULL, reviewed = NULL"
        ))
        .bind(crate::library::json_ids(ids))
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    /// An admin's own word on a song's lyrics ("right" or "wrong"), or None
    /// to take it back.
    pub async fn review_lyrics(&self, track_id: i64, said: Option<&str>) -> Result<bool> {
        Ok(sqlx::query(concat!(
            "INSERT INTO lyrics_checks (track_id, reviewed) SELECT l.track_id, ?1 ",
            written!(),
            " AND l.track_id = ?2
             ON CONFLICT (track_id) DO UPDATE SET reviewed = excluded.reviewed"
        ))
        .bind(said)
        .bind(track_id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    pub async fn lyrics_check(&self, track_id: i64) -> Result<Option<LyricsCheck>> {
        Ok(sqlx::query_as(
            "SELECT track_id, signs, chance, asked, status, error, verdict, shared_pct, lyric_words,
                    heard_words, sure_pct, language, heard, model, checked_at, reviewed
             FROM lyrics_checks WHERE track_id = ?",
        )
        .bind(track_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn lyrics_check_counts(&self) -> Result<LyricsCheckCounts> {
        Ok(sqlx::query_as(
            "SELECT count(*) AS total,
                    count(*) FILTER (WHERE said = 'right') AS right,
                    count(*) FILTER (WHERE said = 'wrong') AS wrong,
                    count(*) FILTER (WHERE said = 'no_singing') AS no_singing,
                    count(*) FILTER (WHERE said = 'unsure') AS unsure,
                    count(*) FILTER (WHERE said IS NULL AND status = 'failed' AND attempts >= ?1) AS failed,
                    count(*) FILTER (WHERE said IS NULL AND attempts < ?1 AND chance > 0) AS odd,
                    count(*) FILTER (WHERE said IS NULL AND attempts < ?1) AS waiting
             FROM (SELECT coalesce(c.reviewed, c.verdict) AS said, coalesce(c.status, 'new') AS status,
                          coalesce(c.attempts, 0) AS attempts, coalesce(c.chance, 0) AS chance
                   FROM lyrics l JOIN tracks t ON t.id = l.track_id
                   LEFT JOIN lyrics_checks c ON c.track_id = l.track_id
                   WHERE l.ai = 0 AND l.instrumental = 0 AND l.plain IS NOT NULL
                     AND t.removed_at IS NULL AND t.linked = 0)",
        )
        .bind(ATTEMPTS)
        .fetch_one(&self.pool)
        .await?)
    }

    /// The lyrics these songs have and what was said of them.
    pub async fn said_of_lyrics(&self, ids: &[i64]) -> Result<Vec<SaidLyrics>> {
        Ok(sqlx::query_as(
            "SELECT l.track_id, coalesce(c.reviewed, c.verdict) AS said, l.source, l.plain, l.synced
             FROM lyrics l LEFT JOIN lyrics_checks c ON c.track_id = l.track_id
             WHERE l.track_id IN (SELECT value FROM json_each(?))",
        )
        .bind(crate::library::json_ids(ids))
        .fetch_all(&self.pool)
        .await?)
    }

    /// The songs whose lyrics are right, for the report.
    pub async fn right_lyrics(&self) -> Result<Vec<RightLyrics>> {
        Ok(sqlx::query_as(
            "SELECT t.id AS track_id, t.path, t.title, t.artist, t.album, t.duration_ms, l.plain
             FROM lyrics_checks c JOIN lyrics l ON l.track_id = c.track_id JOIN tracks t ON t.id = c.track_id
             WHERE t.removed_at IS NULL AND t.linked = 0 AND l.ai = 0 AND l.plain IS NOT NULL
               AND coalesce(c.reviewed, c.verdict) = 'right'
             ORDER BY t.path",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Another DJINN heard these songs sing their lyrics: no need to listen
    /// here. What was settled here already stands. How many were news.
    pub async fn take_right_lyrics(&self, ids: &[i64]) -> Result<u64> {
        let done = sqlx::query(
            "INSERT INTO lyrics_checks (track_id, status, verdict, model, checked_at)
             SELECT value, 'done', 'right', 'report', ? FROM json_each(?) WHERE true
             ON CONFLICT (track_id) DO UPDATE SET
               status = 'done', verdict = 'right', model = 'report', error = NULL, asked = 0,
               checked_at = excluded.checked_at
             WHERE lyrics_checks.reviewed IS NULL
               AND (lyrics_checks.verdict IS NULL OR lyrics_checks.verdict IN ('unsure', 'no_singing'))",
        )
        .bind(now_ms())
        .bind(crate::library::json_ids(ids))
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected())
    }

    /// The songs whose lyrics are wrong, for the report; `odd` adds the
    /// ones that only look it, or where no singing was heard.
    pub async fn wrong_lyrics(&self, odd: bool) -> Result<Vec<WrongLyrics>> {
        Ok(sqlx::query_as(
            "SELECT t.id AS track_id, t.path, t.title, t.artist, t.album, t.duration_ms, l.source, l.synced, l.plain,
                    c.signs, c.verdict, c.reviewed, c.shared_pct, c.lyric_words, c.heard_words,
                    c.sure_pct, c.language, c.heard
             FROM lyrics_checks c JOIN lyrics l ON l.track_id = c.track_id JOIN tracks t ON t.id = c.track_id
             WHERE t.removed_at IS NULL AND t.linked = 0 AND l.ai = 0 AND l.plain IS NOT NULL
               AND (coalesce(c.reviewed, c.verdict) = 'wrong'
                    OR (?1 AND c.reviewed IS NULL
                        AND (c.verdict = 'no_singing' OR (c.verdict IS NULL AND c.chance >= 40))))
             ORDER BY coalesce(c.reviewed, c.verdict, '') <> 'wrong', t.path",
        )
        .bind(odd)
        .fetch_all(&self.pool)
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NewLyrics, ProblemKind, ScannedTrack};

    async fn library(titles: &[&str]) -> (Store, Vec<i64>) {
        let store = Store::open_in_memory().await.unwrap();
        let songs: Vec<ScannedTrack> = titles
            .iter()
            .map(|t| ScannedTrack {
                path: format!("/m/{t}.flac"),
                title: (*t).into(),
                duration_ms: Some(200_000),
                ..Default::default()
            })
            .collect();
        store.save_scanned(&songs).await.unwrap();
        let mut ids = store.library_track_ids().await.unwrap();
        ids.sort_unstable();
        for id in &ids {
            let words = NewLyrics {
                synced: None,
                plain: Some("some words of a song"),
                instrumental: false,
                source: "lrc",
            };
            store.save_read_lyrics(*id, 1, &words).await.unwrap();
        }
        (store, ids)
    }

    const WRONG: CheckedLyrics<'static> = CheckedLyrics {
        verdict: "wrong",
        shared_pct: 0,
        lyric_words: 90,
        heard_words: 120,
        sure_pct: Some(95),
        language: Some("en"),
        heard: "other words",
        model: Some("small"),
    };

    #[tokio::test]
    async fn the_likeliest_wrong_go_first_and_asked_ones_before_them() {
        let (store, ids) = library(&["A", "B", "C"]).await;
        assert!(store.lyrics_without_signs().await.unwrap());
        store
            .save_lyrics_signs(&[
                (ids[0], String::new(), 0),
                (ids[1], "same_words".into(), 50),
                (ids[2], String::new(), 0),
            ])
            .await
            .unwrap();
        assert!(!store.lyrics_without_signs().await.unwrap());
        store.ask_lyrics_checks(&[ids[2]]).await.unwrap();
        // Asked for: taken even while background work waits.
        let first = store.claim_lyrics_check("w", false, true, 1000).await;
        assert_eq!(first.unwrap().unwrap().track_id, ids[2]);
        assert!(!store
            .lyrics_checks_waiting(false, true, 1000)
            .await
            .unwrap());
        let second = store.claim_lyrics_check("w", true, true, 60_000).await;
        assert_eq!(second.unwrap().unwrap().track_id, ids[1]);
        assert_eq!(
            store.lyrics_check_holder(ids[1]).await.unwrap().as_deref(),
            Some("w")
        );
        // Nothing odd about the last one: only a check of everything takes it.
        assert!(!store
            .lyrics_checks_waiting(true, true, 60_000)
            .await
            .unwrap());
        assert!(store
            .lyrics_checks_waiting(true, false, 60_000)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn wrong_lyrics_are_listed_until_they_change_and_are_learned_from() {
        let (store, ids) = library(&["A", "B"]).await;
        store
            .save_lyrics_signs(&[
                (ids[0], "paragraphs".into(), 30),
                (ids[1], "same_words".into(), 50),
            ])
            .await
            .unwrap();
        // Odd enough to list before anyone listens.
        let odd = store.problems(ProblemKind::OddLyrics, 0, 10).await.unwrap();
        assert_eq!(odd.len(), 1);
        assert_eq!(odd[0].track_id, Some(ids[1]));
        store.save_lyrics_check(ids[0], &WRONG).await.unwrap();
        assert_eq!(
            store.problem_count(ProblemKind::WrongLyrics).await.unwrap(),
            1
        );
        // The admin knows better, and can take it back.
        store.review_lyrics(ids[0], Some("right")).await.unwrap();
        assert_eq!(
            store.problem_count(ProblemKind::WrongLyrics).await.unwrap(),
            0
        );
        store.review_lyrics(ids[0], None).await.unwrap();
        assert_eq!(store.wrong_lyrics(false).await.unwrap().len(), 1);
        assert_eq!(store.wrong_lyrics(true).await.unwrap().len(), 2);
        // Other words: off the list, but what the sign meant is kept.
        store
            .save_edited_lyrics(ids[0], None, Some("the right words"))
            .await
            .unwrap();
        assert!(store.lyrics_check(ids[0]).await.unwrap().is_none());
        assert!(store.lyrics_sign_counts().await.unwrap().contains(&(
            "paragraphs".into(),
            0,
            1,
            1
        )));
        let counts = store.lyrics_check_counts().await.unwrap();
        assert_eq!((counts.total, counts.wrong, counts.waiting), (2, 0, 2));
    }

    #[tokio::test]
    async fn what_is_fine_is_kept_by_kind() {
        let (store, _) = library(&["A"]).await;
        let kind = ProblemKind::TitleJunk;
        store.set_problem_fine(kind, "t1", true).await.unwrap();
        assert!(store.problems_fine().await.unwrap()["title_junk"].contains("t1"));
        assert_eq!(store.forget_problems_fine(kind).await.unwrap(), 1);
        assert!(store.problems_fine().await.unwrap().is_empty());
    }
}
