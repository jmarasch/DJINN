//! Gives every song a mark of its sound (`djinn_library::audio_mark`), so a
//! file whose tags another program changed isn't analyzed again. Files read
//! by a library check get theirs then; this goes through the ones from
//! before, in the background, taking its turn like other heavy work.

use std::sync::atomic::{AtomicBool, Ordering};

use djinn_store::Mp3ToCheck;

use crate::state::AppState;

/// Files read per batch (the job waits its turn between batches).
const BATCH: i64 = 400;
/// Files read at once.
const READERS: usize = 4;

static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn start(state: &AppState) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = run(&state).await {
            tracing::warn!(error = %format!("{e:#}"), "marking songs' sound failed");
        }
        RUNNING.store(false, Ordering::Release);
    });
}

async fn run(state: &AppState) -> anyhow::Result<()> {
    let mut first = None;
    loop {
        let batch = state.store.songs_without_mark(BATCH).await?;
        // The same songs again: their files changed since the last library
        // check, which will mark them.
        let Some(id) = batch.first().map(|s| s.id).filter(|id| first != Some(*id)) else {
            return Ok(());
        };
        first = Some(id);
        let go_on = crate::background::wait_turn(state, || async { true }, || async {}).await;
        if !go_on || *state.shutdown.borrow() {
            return Ok(());
        }
        let marks = tokio::task::spawn_blocking(move || read_all(&batch)).await?;
        state.store.save_audio_marks(&marks).await?;
    }
}

/// The marks of files that are still as the library has them.
fn read_all(batch: &[Mp3ToCheck]) -> Vec<(Mp3ToCheck, String)> {
    let chunk = batch.len().div_ceil(READERS).max(1);
    let one = |song: &Mp3ToCheck| {
        let path = std::path::Path::new(&song.path);
        let same = crate::editor_api::stat(path).is_ok_and(|now| now == (song.size, song.mtime));
        // A file that's away for now is marked when it's read again.
        let mark = if same {
            djinn_library::audio_mark::of(path).unwrap_or_default()
        } else {
            String::new()
        };
        (song.clone(), mark)
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = batch
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(one).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}
