//! Party modes: what each party style leans into and what it bans, and
//! which mode is on. A mode is on from its start until it's turned off or
//! the party ends.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{now_ms, Result, Store, EVERYDAY_STYLE, PARTY_STYLE};

/// Setting: the mode that's on; 0 or missing means none.
pub const PARTY_MODE: &str = "party_mode";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum ModeKind {
    Artist,
    Genre,
    Track,
}

/// One thing a mode leans into or bans.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct ModeRule {
    pub kind: ModeKind,
    /// An artist's or song's id, or a genre's name.
    #[serde(rename = "ref")]
    #[sqlx(rename = "ref")]
    pub reference: String,
    /// Leaned into; otherwise banned.
    pub lean: bool,
}

/// A rule with the name to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct NamedRule {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub rule: ModeRule,
    pub name: String,
    /// A song's artist.
    pub artist: Option<String>,
}

impl Store {
    /// The mode that's on, if it still exists.
    pub async fn party_mode(&self) -> Result<Option<i64>> {
        let id = sqlx::query_scalar(
            "SELECT id FROM party_styles WHERE id = \
               (SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'party_mode')",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(id)
    }

    /// Turns a mode on; requests and plays count toward it. Returns false
    /// if there's no such mode.
    pub async fn start_party_mode(&self, id: i64) -> Result<bool> {
        if id == EVERYDAY_STYLE || !self.use_party_style(id).await? {
            return Ok(false);
        }
        self.set_setting(PARTY_MODE, &id.to_string()).await?;
        Ok(true)
    }

    /// Turns the mode off; requests and plays count as everyday ones again.
    pub async fn stop_party_mode(&self) -> Result<()> {
        self.set_setting(PARTY_MODE, "0").await?;
        self.set_setting(PARTY_STYLE, &EVERYDAY_STYLE.to_string())
            .await
    }

    /// What a mode leans into and bans, in the order added.
    pub async fn mode_rules(&self, id: i64) -> Result<Vec<ModeRule>> {
        let rules = sqlx::query_as(
            "SELECT kind, ref, lean FROM party_mode_rules WHERE style_id = ? \
             ORDER BY added_at, kind, ref",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rules)
    }

    /// The same with names. An artist or song that's gone from the library
    /// is left out.
    pub async fn named_mode_rules(&self, id: i64) -> Result<Vec<NamedRule>> {
        let rules = sqlx::query_as(
            "SELECT r.kind, r.ref, r.lean, \
                    CASE r.kind WHEN 'genre' THEN r.ref \
                                WHEN 'artist' THEN ar.name ELSE t.title END AS name, \
                    t.artist \
             FROM party_mode_rules r \
             LEFT JOIN artists ar ON r.kind = 'artist' AND ar.id = CAST(r.ref AS INTEGER) \
             LEFT JOIN tracks t ON r.kind = 'track' AND t.id = CAST(r.ref AS INTEGER) \
             WHERE r.style_id = ? AND (r.kind = 'genre' OR ar.id IS NOT NULL OR t.id IS NOT NULL) \
             ORDER BY name COLLATE NOCASE",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rules)
    }

    /// Adds rules to a mode (moving one between leaning and banned if it's
    /// there already) and takes others off. Returns false if there's no
    /// such mode.
    pub async fn change_mode_rules(
        &self,
        id: i64,
        add: &[ModeRule],
        remove: &[ModeRule],
    ) -> Result<bool> {
        let mut tx = self.write().await?;
        let found = sqlx::query("SELECT 1 FROM party_styles WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .is_some();
        if !found {
            return Ok(false);
        }
        for rule in remove {
            sqlx::query("DELETE FROM party_mode_rules WHERE style_id = ? AND kind = ? AND ref = ?")
                .bind(id)
                .bind(rule.kind)
                .bind(&rule.reference)
                .execute(&mut *tx)
                .await?;
        }
        for rule in add {
            sqlx::query(
                "INSERT INTO party_mode_rules (style_id, kind, ref, lean, added_at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (style_id, kind, ref) DO UPDATE SET lean = excluded.lean",
            )
            .bind(id)
            .bind(rule.kind)
            .bind(&rule.reference)
            .bind(rule.lean)
            .bind(now_ms())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    /// How much of the mode's own mix comes from what it leans into, 0 to
    /// 100. Returns false if there's no such mode.
    pub async fn set_mode_lean_share(&self, id: i64, share: i64) -> Result<bool> {
        let result = sqlx::query("UPDATE party_styles SET lean_share = ? WHERE id = ?")
            .bind(share.clamp(0, 100))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScannedTrack;

    fn rule(kind: ModeKind, reference: &str, lean: bool) -> ModeRule {
        ModeRule {
            kind,
            reference: reference.into(),
            lean,
        }
    }

    #[tokio::test]
    async fn rules_are_added_moved_and_taken_off() {
        let store = Store::open_in_memory().await.unwrap();
        store
            .save_scanned(&[ScannedTrack {
                path: "/m/a.flac".into(),
                title: "Song".into(),
                artist: Some("Artist".into()),
                ..Default::default()
            }])
            .await
            .unwrap();
        let track = store.known_files().await.unwrap()[0].id.to_string();
        let mode = store.create_party_style("Halloween").await.unwrap();
        assert_eq!(mode.lean_share, 70);

        let country = rule(ModeKind::Genre, "Country", false);
        let song = rule(ModeKind::Track, &track, false);
        let gone = rule(ModeKind::Artist, "999", true);
        assert!(store
            .change_mode_rules(mode.id, &[country.clone(), song.clone(), gone], &[])
            .await
            .unwrap());
        let named = store.named_mode_rules(mode.id).await.unwrap();
        assert_eq!(
            named.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["Country", "Song"],
            "an artist that's gone isn't listed"
        );
        assert_eq!(named[1].artist.as_deref(), Some("Artist"));

        // Leaning into a banned genre moves it, whatever its capitals.
        store
            .change_mode_rules(mode.id, &[rule(ModeKind::Genre, "country", true)], &[song])
            .await
            .unwrap();
        let genres: Vec<_> = store
            .mode_rules(mode.id)
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.kind != ModeKind::Artist)
            .collect();
        assert_eq!(genres, [rule(ModeKind::Genre, "Country", true)]);
        let listed = store.party_style(mode.id).await.unwrap().unwrap();
        assert_eq!((listed.leans, listed.bans), (2, 0));
        assert!(!store.change_mode_rules(99, &[country], &[]).await.unwrap());

        // The rules go with the mode.
        store.delete_party_style(mode.id).await.unwrap();
        assert!(store.mode_rules(mode.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_mode_that_ends_hands_learning_back_to_everyday() {
        let store = Store::open_in_memory().await.unwrap();
        let mode = store.create_party_style("Halloween").await.unwrap();
        assert_eq!(store.party_mode().await.unwrap(), None);
        assert!(!store.start_party_mode(EVERYDAY_STYLE).await.unwrap());
        assert!(!store.start_party_mode(99).await.unwrap());
        assert!(store.start_party_mode(mode.id).await.unwrap());
        assert_eq!(store.party_mode().await.unwrap(), Some(mode.id));
        assert_eq!(store.active_party_style().await.unwrap(), Some(mode.id));
        store.stop_party_mode().await.unwrap();
        assert_eq!(store.party_mode().await.unwrap(), None);
        assert_eq!(
            store.active_party_style().await.unwrap(),
            Some(EVERYDAY_STYLE)
        );
    }
}
