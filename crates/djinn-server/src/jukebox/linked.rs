//! Songs from linked servers play from a copy fetched first. The jukebox
//! never waits for one: it asks for the songs coming up early, and a song
//! that isn't here yet lets the next one that is go first.

use std::collections::HashSet;
use std::path::PathBuf;

/// Requests looked at for fetching ahead.
pub const FETCH_AHEAD: usize = 4;

/// Where a linked song's file stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedFile {
    /// Fetched; play this file.
    Ready(PathBuf),
    /// On its way (or about to be).
    Coming,
    /// It couldn't be fetched; skip it.
    Failed,
}

/// Fetches linked songs' files.
pub trait LinkedFiles: Send + Sync {
    /// The song's file, starting a fetch when it isn't here.
    fn file(&self, track_id: i64) -> LinkedFile;
    /// Songs coming up, soonest first: fetched ahead and kept meanwhile.
    fn want(&self, track_ids: &[i64]);
    /// The file wouldn't play: throw it away.
    fn broken(&self, track_id: i64);
}

impl super::Jukebox {
    pub fn set_linked_files(&mut self, files: std::sync::Arc<dyn LinkedFiles>) {
        self.linked_files = Some(files);
    }

    /// A linked song's file arrived (or failed for good): it may go in
    /// the next slot now.
    pub async fn linked_ready(&mut self) -> anyhow::Result<()> {
        self.refresh_next().await?;
        self.broadcast_now_playing();
        Ok(())
    }

    /// Of `ids`, the linked songs not here yet. Asks for each.
    pub(super) async fn not_here_yet(&self, ids: &[i64]) -> anyhow::Result<HashSet<i64>> {
        let Some(files) = &self.linked_files else {
            return Ok(HashSet::new());
        };
        let linked = self.store.linked_among(ids).await?;
        Ok(linked
            .into_iter()
            .filter(|&id| files.file(id) == LinkedFile::Coming)
            .collect())
    }

    /// Asks for the linked songs coming up: the one lined up, the first
    /// requests and the plan, so they're here by their turn.
    pub(super) async fn fetch_ahead(&self) -> anyhow::Result<()> {
        let Some(files) = &self.linked_files else {
            return Ok(());
        };
        let mut ids: Vec<i64> = Vec::new();
        if let Some(q) = &self.queued {
            ids.push(q.track.id);
        }
        for item in self.store.queue(self.room).await?.iter().take(FETCH_AHEAD) {
            ids.push(item.track.id);
        }
        ids.extend(self.planned.iter().map(|p| p.track.id));
        let linked = self.store.linked_among(&ids).await?;
        if linked.is_empty() {
            return Ok(());
        }
        let mut wanted: Vec<i64> = Vec::new();
        for id in ids {
            if linked.contains(&id) && !wanted.contains(&id) {
                wanted.push(id);
            }
        }
        files.want(&wanted);
        Ok(())
    }
}
