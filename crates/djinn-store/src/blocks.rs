//! DJINN GO: hearts on genres, and "never play" on artists, albums,
//! genres (migration 82) and single songs (migration 83). Each person's own; the party never reads them.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{now_ms, Result, Store};

/// What "never play" is on.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum BlockKind {
    Artist,
    Album,
    Genre,
    Track,
}

/// Something someone never wants GO to pick for them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct Block {
    pub kind: BlockKind,
    /// The artist's, album's or song's id, or the genre's normalized name.
    #[sqlx(rename = "ref")]
    #[serde(rename = "ref")]
    pub reference: String,
    /// As shown when it was blocked (an artist's or album's current name
    /// when it still exists).
    pub name: String,
    pub at: i64,
}

/// A heart on a genre.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct LikedGenre {
    /// Normalized, as songs' genres are matched.
    pub genre: String,
    /// As shown when it was liked.
    pub name: String,
}

impl Store {
    pub async fn set_block(
        &self,
        user_id: i64,
        kind: BlockKind,
        reference: &str,
        name: &str,
        on: bool,
    ) -> Result<()> {
        if on {
            sqlx::query(
                "INSERT INTO go_blocks (user_id, kind, ref, name, at) VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT (user_id, kind, ref) DO UPDATE SET name = excluded.name",
            )
            .bind(user_id)
            .bind(kind)
            .bind(reference)
            .bind(name)
            .bind(now_ms())
            .execute(&self.pool)
            .await?;
        } else {
            sqlx::query("DELETE FROM go_blocks WHERE user_id = ? AND kind = ? AND ref = ?")
                .bind(user_id)
                .bind(kind)
                .bind(reference)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    /// Everything someone blocked, newest first, artists and albums under
    /// their current names.
    pub async fn blocks(&self, user_id: i64) -> Result<Vec<Block>> {
        Ok(sqlx::query_as(
            "SELECT b.kind, b.ref, coalesce(
                 CASE b.kind
                     WHEN 'artist' THEN (SELECT name FROM artists WHERE id = CAST(b.ref AS INTEGER))
                     WHEN 'album' THEN (SELECT title FROM albums WHERE id = CAST(b.ref AS INTEGER))
                     WHEN 'track' THEN (SELECT title FROM tracks WHERE id = CAST(b.ref AS INTEGER))
                 END, b.name) AS name, b.at
             FROM go_blocks b WHERE b.user_id = ? ORDER BY b.at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn set_genre_like(
        &self,
        user_id: i64,
        genre: &str,
        name: &str,
        on: bool,
    ) -> Result<()> {
        if on {
            sqlx::query(
                "INSERT INTO go_genre_likes (user_id, genre, name, at) VALUES (?, ?, ?, ?)
                 ON CONFLICT (user_id, genre) DO UPDATE SET name = excluded.name",
            )
            .bind(user_id)
            .bind(genre)
            .bind(name)
            .bind(now_ms())
            .execute(&self.pool)
            .await?;
        } else {
            sqlx::query("DELETE FROM go_genre_likes WHERE user_id = ? AND genre = ?")
                .bind(user_id)
                .bind(genre)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    /// Genres someone hearted, newest first.
    pub async fn liked_genres(&self, user_id: i64) -> Result<Vec<LikedGenre>> {
        Ok(sqlx::query_as(
            "SELECT genre, name FROM go_genre_likes WHERE user_id = ? ORDER BY at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;

    async fn store_with_user() -> (Store, i64) {
        let store = Store::open_in_memory().await.unwrap();
        let user = store.create_user("kim", "h", Role::User).await.unwrap();
        (store, user.id)
    }

    #[tokio::test]
    async fn blocks_come_and_go() {
        let (store, kim) = store_with_user().await;
        store
            .set_block(kim, BlockKind::Genre, "death metal", "Death Metal", true)
            .await
            .unwrap();
        store
            .set_block(kim, BlockKind::Artist, "77", "Gone Artist", true)
            .await
            .unwrap();
        store
            .set_block(kim, BlockKind::Track, "5", "A Song", true)
            .await
            .unwrap();
        // Twice is fine.
        store
            .set_block(kim, BlockKind::Artist, "77", "Gone Artist", true)
            .await
            .unwrap();
        let blocks = store.blocks(kim).await.unwrap();
        assert_eq!(blocks.len(), 3);
        assert!(blocks
            .iter()
            .any(|b| b.kind == BlockKind::Artist && b.name == "Gone Artist"));
        store
            .set_block(kim, BlockKind::Artist, "77", "", false)
            .await
            .unwrap();
        let blocks = store.blocks(kim).await.unwrap();
        assert_eq!(blocks.len(), 2);
        assert!(blocks.iter().any(|b| b.kind == BlockKind::Track));
        assert!(blocks.iter().any(|b| b.reference == "death metal"));
    }

    #[tokio::test]
    async fn genre_hearts_come_and_go() {
        let (store, kim) = store_with_user().await;
        store
            .set_genre_like(kim, "synth pop", "Synth Pop", true)
            .await
            .unwrap();
        assert_eq!(store.liked_genres(kim).await.unwrap()[0].name, "Synth Pop");
        store
            .set_genre_like(kim, "synth pop", "", false)
            .await
            .unwrap();
        assert!(store.liked_genres(kim).await.unwrap().is_empty());
    }
}
