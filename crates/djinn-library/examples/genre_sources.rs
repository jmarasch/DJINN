//! Tries the genre sources on a COPY of a database (opening one applies
//! migrations, so never point it at the live one):
//!
//! cargo run --release -p djinn-library --example genre_sources -- <copy.db> [--ids 12,34] [--choose]
//!
//! Asks every source that's on, in the database's order, about the albums
//! given by id (or nothing with `--choose`, which only works out chosen
//! genres from the answers kept), then prints each album's answers and the
//! genres chosen. The Discogs token comes from `DJINN_DISCOGS_TOKEN` or the
//! database's setting; MusicBrainz's contact from the database.

use djinn_library::genre_sources::{self as sources, Accounts};
use djinn_library::online::GenreFetch;
use djinn_store::Store;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(db) = args.first() else {
        return Err("usage: genre_sources <COPY of a database> [--ids 12,34] [--choose]".into());
    };
    let ids: Vec<i64> = args
        .iter()
        .position(|a| a == "--ids")
        .and_then(|i| args.get(i + 1))
        .map(|list| {
            list.split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let store = Store::open(std::path::Path::new(db)).await?;

    if !ids.is_empty() {
        let discogs = std::env::var("DJINN_DISCOGS_TOKEN")
            .ok()
            .or(store.get_setting(sources::DISCOGS_TOKEN).await?)
            .filter(|t| !t.trim().is_empty());
        let contact = store
            .get_setting("musicbrainz_contact")
            .await?
            .filter(|c| !c.trim().is_empty());
        let accounts = Accounts {
            discogs,
            musicbrainz: contact,
            spotify: None,
        };
        let order = sources::order(&store).await?;
        let mut musicbrainz = None;
        for setting in order.iter().filter(|s| s.on) {
            let source = setting.source;
            if let Some(why) = accounts.missing(source) {
                println!("{}: skipped, {why}", source.key());
                continue;
            }
            for album in store.albums_without_answer(source.key()).await? {
                if !ids.contains(&album.id) {
                    continue;
                }
                let answer = sources::ask(
                    source,
                    &accounts,
                    &mut musicbrainz,
                    &album.artist,
                    &album.title,
                )
                .await;
                let (matched, genres) = match answer {
                    GenreFetch::Found { matched, genres } => (Some(matched), genres.join(", ")),
                    GenreFetch::NotFound => (None, String::new()),
                    GenreFetch::Failed(why) | GenreFetch::Unavailable(why) => {
                        println!(
                            "{}: {} - {}: {why}",
                            source.key(),
                            album.artist,
                            album.title
                        );
                        continue;
                    }
                };
                store
                    .save_genre_answer(album.id, source.key(), matched.as_deref(), &genres)
                    .await?;
            }
        }
    }

    let choice = sources::choose(&store, &[]).await?;
    println!(
        "chosen: {} songs, {} albums, {} artists changed",
        choice.songs, choice.albums, choice.artists
    );
    for id in &ids {
        println!("\nalbum {id}");
        for answer in store.album_genre_answers(*id).await? {
            println!(
                "  {:<12} {:<50} {}",
                answer.source,
                answer.matched.as_deref().unwrap_or("(not found)"),
                answer.genres
            );
        }
    }
    let unknown = sources::unknown_words(&store).await?;
    if !unknown.is_empty() {
        println!("\nwords the genre web doesn't know:");
        for w in unknown.iter().take(40) {
            let hand = if w.by_hand { ", by hand" } else { "" };
            println!("  {} ({}{hand})", w.word, w.albums);
        }
    }
    Ok(())
}
