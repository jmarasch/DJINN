//! Times each Library Problems count and first page:
//! `cargo run --release -p djinn-store --example problems_bench -- <COPY of a database>`.
//! Opening a database applies migrations, so never point it at the live one.

use std::time::Instant;

use djinn_store::Store;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("which database?")?;
    let store = Store::open(std::path::Path::new(&path)).await?;
    let started = Instant::now();
    let counts = store.problem_counts().await?;
    println!("all counts: {} ms", started.elapsed().as_millis());
    for (kind, count) in counts {
        let started = Instant::now();
        store.problem_count(kind).await?;
        let counted = started.elapsed().as_millis();
        let started = Instant::now();
        store.problems(kind, 0, 100).await?;
        println!(
            "{:>22} {count:>6}  count {counted:>5} ms  page {:>5} ms",
            kind.as_str(),
            started.elapsed().as_millis()
        );
    }
    let started = Instant::now();
    let _ = store.duplicate_candidates(1).await?;
    println!("duplicate candidates {} ms", started.elapsed().as_millis());
    let started = Instant::now();
    let _ = store.present_move_files().await?;
    println!("move files {} ms", started.elapsed().as_millis());
    let started = Instant::now();
    println!(
        "vanished {} ({} ms)",
        store.vanished_songs_with_print(0, 1).await?.len(),
        started.elapsed().as_millis()
    );
    println!("{:?}", store.loudness_progress(1, 1).await?);
    Ok(())
}
