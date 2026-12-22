//! Genre sources (migration 84): each online source's answer for each album
//! (`genre_answers`), and the genre DJINN shows and plays each song by
//! (`tracks.chosen_genre`), worked out from them by
//! `djinn_library::genre_sources::choose`. Library checks never write the
//! chosen genre, so the database stays master over the files.

use serde::Serialize;
use sqlx::FromRow;

use crate::{now_ms, Result, Store};

/// One source's answer for one album.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct GenreAnswer {
    pub album_id: i64,
    pub source: String,
    /// What it matched; None when it didn't find the album.
    pub matched: Option<String>,
    /// As the source gave them, comma separated.
    pub genres: String,
}

/// A song's genre set by hand, with its album.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct HandGenre {
    pub album_id: Option<i64>,
    pub title: String,
    pub artist: String,
    pub genre: String,
}

/// An album and one source's answer for it, with its names.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct AnsweredAlbum {
    pub album_id: i64,
    pub source: String,
    pub genres: String,
    pub title: String,
    pub artist: String,
}

/// An album a source hasn't been asked about yet.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct AlbumToAsk {
    pub id: i64,
    pub title: String,
    pub artist: String,
}

/// What the choice needs to know about one playable song.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct GenreChoiceRow {
    pub id: i64,
    pub album_id: Option<i64>,
    pub artist_id: Option<i64>,
    /// The genre read from the file (with any hand correction laid over it).
    pub genre: Option<String>,
    /// A genre set by hand (Edit tags, the Library Editor's database side).
    pub edit_genre: Option<String>,
    pub chosen_genre: Option<String>,
}

/// How much a genre rebuild would clear.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, FromRow)]
pub struct GenreCounts {
    pub songs: i64,
    pub albums: i64,
    pub artists: i64,
    pub corrections: i64,
    pub answers: i64,
}

impl Store {
    /// Keeps a source's answer for an album (found or not).
    pub async fn save_genre_answer(
        &self,
        album_id: i64,
        source: &str,
        matched: Option<&str>,
        genres: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO genre_answers (album_id, source, matched, genres, checked_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (album_id, source) DO UPDATE SET
                 matched = excluded.matched, genres = excluded.genres,
                 checked_at = excluded.checked_at",
        )
        .bind(album_id)
        .bind(source)
        .bind(matched)
        .bind(genres)
        .bind(now_ms())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Every answer kept.
    pub async fn genre_answers(&self) -> Result<Vec<GenreAnswer>> {
        let rows = sqlx::query_as(
            "SELECT album_id, source, matched, genres FROM genre_answers ORDER BY album_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Albums with songs whose found answers mention `text` (any case),
    /// with their title and artist, for listing the albums behind a word.
    pub async fn albums_answering(&self, text: &str) -> Result<Vec<AnsweredAlbum>> {
        let rows = sqlx::query_as(
            "SELECT ga.album_id, ga.source, ga.genres, al.title, ar.name AS artist
             FROM genre_answers ga
             JOIN albums al ON al.id = ga.album_id
             JOIN artists ar ON ar.id = al.artist_id
             WHERE ga.matched IS NOT NULL AND instr(lower(ga.genres), lower(?)) > 0
               AND EXISTS (SELECT 1 FROM tracks t
                           WHERE t.album_id = al.id AND t.removed_at IS NULL)
             ORDER BY lower(ar.name), lower(al.title), ga.source",
        )
        .bind(text)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Songs with a genre set by hand: album, its title and artist, and the
    /// genre as typed.
    pub async fn hand_genres(&self) -> Result<Vec<HandGenre>> {
        let rows = sqlx::query_as(
            "SELECT t.album_id, coalesce(al.title, '') AS title,
                    coalesce(ar.name, '') AS artist, e.genre
             FROM tag_edits e
             JOIN tracks t ON t.id = e.track_id
             LEFT JOIN albums al ON al.id = t.album_id
             LEFT JOIN artists ar ON ar.id = al.artist_id
             WHERE t.removed_at IS NULL AND trim(coalesce(e.genre, '')) <> ''
             ORDER BY lower(ar.name), lower(al.title)",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// One album's answers, for its menu.
    pub async fn album_genre_answers(&self, album_id: i64) -> Result<Vec<GenreAnswer>> {
        let rows = sqlx::query_as(
            "SELECT album_id, source, matched, genres FROM genre_answers WHERE album_id = ?",
        )
        .bind(album_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Albums with playable songs that `source` hasn't answered for yet.
    pub async fn albums_without_answer(&self, source: &str) -> Result<Vec<AlbumToAsk>> {
        let rows = sqlx::query_as(
            "SELECT al.id, al.title, ar.name AS artist FROM albums al
             JOIN artists ar ON ar.id = al.artist_id
             WHERE EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = al.id AND t.removed_at IS NULL AND t.linked = 0)
               AND NOT EXISTS (SELECT 1 FROM genre_answers g
                               WHERE g.album_id = al.id AND g.source = ?)
             ORDER BY ar.name COLLATE NOCASE, al.title COLLATE NOCASE",
        )
        .bind(source)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Every playable song, for working out chosen genres. A linked
    /// server's song comes with the genre its owner settled on, which
    /// counts as set by hand here, so nothing asks about it again.
    pub async fn genre_choice_rows(&self) -> Result<Vec<GenreChoiceRow>> {
        let rows = sqlx::query_as(
            "SELECT t.id, t.album_id, t.artist_id, t.genre,
                    CASE WHEN t.linked = 1 THEN t.genre ELSE e.genre END AS edit_genre,
                    t.chosen_genre
             FROM tracks t LEFT JOIN tag_edits e ON e.track_id = t.id
             WHERE t.removed_at IS NULL",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// Every album with songs, and whether they have a genre (DJINN's
    /// chosen one, else the file's, as every list shows it).
    pub async fn albums_with_genre(&self) -> Result<Vec<(i64, bool)>> {
        let rows = sqlx::query_as(
            "SELECT album_id, max(coalesce(chosen_genre, genre, '') <> '')
             FROM tracks WHERE removed_at IS NULL AND linked = 0 AND album_id IS NOT NULL
             GROUP BY album_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    /// (id, genres) of every album and artist, to see what changed.
    pub async fn album_and_artist_genres(
        &self,
    ) -> Result<(Vec<(i64, Option<String>)>, Vec<(i64, Option<String>)>)> {
        let albums = sqlx::query_as("SELECT id, genres FROM albums")
            .fetch_all(self.pool())
            .await?;
        let artists = sqlx::query_as("SELECT id, genres FROM artists")
            .fetch_all(self.pool())
            .await?;
        Ok((albums, artists))
    }

    /// Writes chosen genres: songs' (`''` for none), albums' and artists'
    /// (None for none). Only pass what changed; one transaction.
    pub async fn apply_genre_choice(
        &self,
        songs: &[(i64, String)],
        albums: &[(i64, Option<String>)],
        artists: &[(i64, Option<String>)],
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        for (id, genre) in songs {
            sqlx::query("UPDATE tracks SET chosen_genre = ? WHERE id = ?")
                .bind(genre)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        for (id, genres) in albums {
            sqlx::query("UPDATE albums SET genres = ? WHERE id = ?")
                .bind(genres)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        for (id, genres) in artists {
            sqlx::query("UPDATE artists SET genres = ? WHERE id = ?")
                .bind(genres)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// What a genre rebuild would clear.
    pub async fn genre_counts(&self) -> Result<GenreCounts> {
        let counts = sqlx::query_as(
            "SELECT
                (SELECT count(*) FROM tracks WHERE removed_at IS NULL AND linked = 0
                   AND coalesce(chosen_genre, genre, '') <> '') AS songs,
                (SELECT count(*) FROM albums WHERE coalesce(genres, '') <> '') AS albums,
                (SELECT count(*) FROM artists WHERE coalesce(genres, '') <> '') AS artists,
                (SELECT count(*) FROM tag_edits WHERE genre IS NOT NULL) AS corrections,
                (SELECT count(*) FROM genre_answers) AS answers",
        )
        .fetch_one(self.pool())
        .await?;
        Ok(counts)
    }

    /// Clears every genre DJINN worked out: each source's answers, songs'
    /// chosen genres, albums' and artists' genres and the AI styles taken
    /// off songs. Genres set by hand stay.
    pub async fn clear_genres(&self) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("DELETE FROM genre_answers")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE tracks SET chosen_genre = NULL WHERE chosen_genre IS NOT NULL")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE albums SET genres = NULL WHERE genres IS NOT NULL")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE artists SET genres = NULL WHERE genres IS NOT NULL")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM removed_styles")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// (id, path, DJINN's genre: the chosen one, else the song's own) of
    /// songs after `after`, by id, for writing genres into the files.
    pub async fn genre_file_rows(
        &self,
        after: i64,
        limit: i64,
    ) -> Result<Vec<(i64, String, String)>> {
        let rows = sqlx::query_as(
            "SELECT t.id, t.path, coalesce(t.chosen_genre, t.genre, '')
             FROM tracks t
             WHERE t.removed_at IS NULL AND t.linked = 0 AND t.id > ?
             ORDER BY t.id LIMIT ?",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn answers_are_kept_per_source_and_cleared() {
        let store = Store::open_in_memory().await.unwrap();
        let artist: i64 =
            sqlx::query_scalar("INSERT INTO artists (name) VALUES ('Band') RETURNING id")
                .fetch_one(store.pool())
                .await
                .unwrap();
        let album: i64 = sqlx::query_scalar(
            "INSERT INTO albums (title, artist_id, genres) VALUES ('Record', ?, 'rock') RETURNING id",
        )
        .bind(artist)
        .fetch_one(store.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO tracks (path, size, mtime, title, genre, artist_id, album_id, added_at, chosen_genre)
             VALUES ('/m/a.mp3', 1, 1, 'Song', 'Rock', ?, ?, 0, 'Punk rock')",
        )
        .bind(artist)
        .bind(album)
        .execute(store.pool())
        .await
        .unwrap();
        assert_eq!(
            store.albums_without_answer("discogs").await.unwrap().len(),
            1
        );
        store
            .save_genre_answer(album, "discogs", Some("Band - Record"), "Rock, Punk")
            .await
            .unwrap();
        store
            .save_genre_answer(album, "deezer", None, "")
            .await
            .unwrap();
        assert!(store
            .albums_without_answer("discogs")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(store.albums_without_answer("apple").await.unwrap().len(), 1);
        assert_eq!(store.genre_answers().await.unwrap().len(), 2);
        // Asked again: the answer is replaced, not added.
        store
            .save_genre_answer(album, "discogs", Some("Band - Record"), "Punk")
            .await
            .unwrap();
        let answers = store.album_genre_answers(album).await.unwrap();
        assert_eq!(answers.len(), 2);
        assert!(answers.iter().any(|a| a.genres == "Punk"));

        let counts = store.genre_counts().await.unwrap();
        assert_eq!((counts.songs, counts.albums, counts.answers), (1, 1, 2));
        store.clear_genres().await.unwrap();
        let counts = store.genre_counts().await.unwrap();
        // The file's own tag is still there for reference.
        assert_eq!((counts.songs, counts.albums, counts.answers), (1, 0, 0));
        let rows = store.genre_choice_rows().await.unwrap();
        assert_eq!(rows[0].chosen_genre, None);
        assert_eq!(rows[0].genre.as_deref(), Some("Rock"));
    }
}
