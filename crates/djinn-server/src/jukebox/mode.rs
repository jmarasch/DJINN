//! The party mode that's on, as the jukebox sees it: which songs are banned
//! and which to lean into. `party_modes.rs` works them out from the mode's
//! rules; here they're only looked up.

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

/// A mode's rules worked out for the whole library.
#[derive(Debug, Default)]
pub struct ModeSongs {
    pub id: i64,
    pub name: String,
    pub banned: HashSet<i64>,
    /// Songs leaned into (never banned ones).
    pub leaned: HashSet<i64>,
    /// How much of the mode's mix comes from `leaned`, 0 to 1.
    pub lean_share: f32,
    /// Artists and albums with nothing left to play.
    pub banned_artists: HashSet<i64>,
    pub banned_albums: HashSet<i64>,
    /// Banned genres' names, as songs carry them (normalized).
    pub banned_genres: HashSet<String>,
}

impl ModeSongs {
    pub fn allows(&self, id: i64) -> bool {
        !self.banned.contains(&id)
    }

    /// `pool` (id, weight) without banned songs, and weighed so the leaned
    /// ones make up `lean_share` of it. Leaning never makes them rarer than
    /// they already are.
    pub fn mix(&self, mut pool: Vec<(i64, f32)>) -> Vec<(i64, f32)> {
        pool.retain(|(id, _)| self.allows(*id));
        let (mut leaned, mut others) = (0.0f32, 0.0f32);
        for (id, w) in &pool {
            if self.leaned.contains(id) {
                leaned += w.max(0.0);
            } else {
                others += w.max(0.0);
            }
        }
        let share = self.lean_share.clamp(0.0, 1.0);
        if leaned <= 0.0 || others <= 0.0 || leaned / (leaned + others) >= share {
            return pool;
        }
        // The others weigh less, rather than the leaned more, so a share of
        // everything leaves them out.
        let keep = leaned * (1.0 - share) / (share * others);
        for (id, w) in &mut pool {
            if !self.leaned.contains(id) {
                *w *= keep;
            }
        }
        pool
    }
}

/// The mode that's on for the whole house, shared by every room's jukebox.
#[derive(Debug, Default)]
pub struct RunningMode(RwLock<Option<Arc<ModeSongs>>>);

impl RunningMode {
    pub fn get(&self) -> Option<Arc<ModeSongs>> {
        self.0.read().ok().and_then(|mode| mode.clone())
    }

    pub fn set(&self, mode: Option<Arc<ModeSongs>>) {
        if let Ok(mut current) = self.0.write() {
            *current = mode;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(banned: &[i64], leaned: &[i64], lean_share: f32) -> ModeSongs {
        ModeSongs {
            banned: banned.iter().copied().collect(),
            leaned: leaned.iter().copied().collect(),
            lean_share,
            ..ModeSongs::default()
        }
    }

    /// The part of the draws that go to `ids`.
    fn share(pool: &[(i64, f32)], ids: &[i64]) -> f32 {
        let total: f32 = pool.iter().map(|p| p.1).sum();
        let theirs: f32 = pool
            .iter()
            .filter(|p| ids.contains(&p.0))
            .map(|p| p.1)
            .sum();
        theirs / total
    }

    #[test]
    fn a_mix_leaves_out_bans_and_leans_as_far_as_asked() {
        let pool: Vec<(i64, f32)> = (1..=100).map(|id| (id, 1.0)).collect();
        let mixed = mode(&[1, 2], &[3, 4], 0.7).mix(pool.clone());
        assert_eq!(mixed.len(), 98);
        assert!((share(&mixed, &[3, 4]) - 0.7).abs() < 1e-3);

        // All of it: nothing else comes up.
        let only = mode(&[], &[3, 4], 1.0).mix(pool.clone());
        assert!((share(&only, &[3, 4]) - 1.0).abs() < 1e-6);

        // Already more of the library than asked for: left as it is.
        let most: Vec<i64> = (1..=90).collect();
        assert_eq!(mode(&[], &most, 0.5).mix(pool.clone()), pool);
        // Nothing to lean into, or leaning turned down.
        assert_eq!(mode(&[], &[], 0.7).mix(pool.clone()), pool);
        assert_eq!(mode(&[], &[3], 0.0).mix(pool.clone()), pool);
    }
}
