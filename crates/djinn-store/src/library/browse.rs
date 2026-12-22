//! Browsing the library a page at a time, the A to Z (or year) jumps
//! beside each list, and search.

use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One list in its order, with where each letter or year starts.
#[derive(Debug)]
struct Listed<T> {
    items: Vec<T>,
    jumps: Vec<Jump>,
}

impl<T> Listed<T> {
    fn page(&self, offset: i64, limit: i64) -> &[T] {
        let start = usize::try_from(offset).unwrap_or(0).min(self.items.len());
        let end = start
            .saturating_add(usize::try_from(limit).unwrap_or(0))
            .min(self.items.len());
        &self.items[start..end]
    }

    fn total(&self) -> i64 {
        i64::try_from(self.items.len()).unwrap_or(i64::MAX)
    }
}

#[derive(Debug, Default)]
struct Lists {
    version: i64,
    artists: HashMap<(bool, ArtistSort), Arc<Listed<ArtistSummary>>>,
    albums: HashMap<(AlbumSort, AlbumFilter), Arc<Listed<Album>>>,
    /// Songs are read a page at a time, so only their order is kept.
    tracks: HashMap<TrackSort, Arc<Listed<i64>>>,
    /// Albums that are the same album filed twice.
    album_twins: Option<Arc<Vec<crate::AlbumTwin>>>,
}

/// Library lists worked out once and kept until `browse_version` says the
/// library changed, so pages and jumps don't repeat the same counting and
/// sorting over the whole library. Holding the lock while building means a
/// page and its jumps arriving together only build a list once.
#[derive(Debug, Default)]
pub(crate) struct BrowseMemo(tokio::sync::Mutex<Lists>);

/// A cancelled browse request discards its connection, so an unfinished
/// statement cannot affect the next request using that connection.
struct TimedBrowse {
    conn: sqlx::pool::PoolConnection<Sqlite>,
    clean: bool,
}

impl TimedBrowse {
    async fn acquire(pool: &sqlx::SqlitePool) -> Result<Self> {
        let mut conn = pool.acquire().await?;
        let deadline = Instant::now() + Duration::from_secs(60);
        conn.lock_handle()
            .await?
            .set_progress_handler(10_000, move || Instant::now() < deadline);
        Ok(Self { conn, clean: false })
    }

    async fn finish(mut self) -> Result<()> {
        self.conn.lock_handle().await?.remove_progress_handler();
        self.clean = true;
        Ok(())
    }
}

impl Drop for TimedBrowse {
    fn drop(&mut self) {
        if !self.clean {
            self.conn.close_on_drop();
        }
    }
}

// The counted artist list is shared by pages, totals, and jump positions.
// Keep the normal list free of album classification work. When collaborations
// are hidden, find artists with a regular album (or an albumless song) once,
// rather than running album_kind for every track of every artist.
macro_rules! artist_browse {
    () => {
        concat!(
            " FROM (",
            artist_counts!(),
            ") summary WHERE track_count > 0 AND lower(name) NOT IN
              ('various artists', 'various', 'va', 'v.a.', 'soundtrack', 'soundtracks', 'ost', 'original soundtrack')"
        )
    };
}

macro_rules! primary_artists {
    () => {
        concat!(
            " AND summary.id IN (
                SELECT al.artist_id FROM albums al JOIN artists ar ON ar.id = al.artist_id
                WHERE ",
            album_kind!(),
            " = 'regular' AND EXISTS (
                    SELECT 1 FROM tracks t WHERE t.album_id = al.id AND t.removed_at IS NULL)
                UNION SELECT t.artist_id FROM tracks t
                WHERE t.album_id IS NULL AND t.removed_at IS NULL)"
        )
    };
}

// Whoever had a song added most recently first. Songs added in one scan share
// a time, so names settle the rest.
macro_rules! artists_by_added {
    () => {
        concat!(
            " ORDER BY (SELECT max(t.added_at) FROM tracks t WHERE ",
            available!(),
            " AND t.id IN ",
            artist_songs!("summary.id"),
            ") DESC, ",
            sort_key!("name")
        )
    };
}

impl Store {
    /// The kept lists, emptied first if the library has changed.
    async fn lists(&self) -> Result<tokio::sync::MutexGuard<'_, Lists>> {
        let mut lists = self.browse.0.lock().await;
        let version = sqlx::query_scalar("SELECT version FROM browse_version")
            .fetch_one(&self.pool)
            .await?;
        if lists.version != version {
            *lists = Lists {
                version,
                ..Lists::default()
            };
        }
        Ok(lists)
    }

    /// Pairs of albums by one artist whose songs are nearly the same (at
    /// least 85% of the larger one's songs at the same disc and track number
    /// with the same title, and nearly the same number of songs): the same
    /// album filed twice, as a copy in another
    /// folder or under a slightly different name. A deluxe edition with
    /// extra songs isn't one, and a song on several albums isn't either.
    pub(crate) async fn album_twins(&self) -> Result<Arc<Vec<crate::AlbumTwin>>> {
        let mut lists = self.lists().await?;
        if let Some(found) = &lists.album_twins {
            return Ok(Arc::clone(found));
        }
        let twins: Vec<crate::AlbumTwin> = sqlx::query_as(
            "WITH t AS (
                 SELECT t.album_id, a.artist_id,
                        coalesce(t.disc_no, 1) || ':' || coalesce(t.track_no, '') || ':'
                            || lower(trim(t.title)) AS k
                 FROM tracks t JOIN albums a ON a.id = t.album_id
                 WHERE t.removed_at IS NULL
                 GROUP BY t.album_id, a.artist_id, k),
             n AS (SELECT album_id, count(*) AS n,
                          (SELECT coalesce(sum(x.duration_ms), 0) FROM tracks x
                           WHERE x.album_id = t.album_id AND x.removed_at IS NULL) AS ms
                   FROM t GROUP BY album_id HAVING count(*) >= 3),
             pairs AS (
                 SELECT x.album_id AS a, y.album_id AS b, count(*) AS shared
                 FROM t x JOIN t y
                   ON y.artist_id = x.artist_id AND y.k = x.k AND y.album_id > x.album_id
                 GROUP BY x.album_id, y.album_id)
             SELECT p.a, p.b, p.shared, na.n AS a_songs, nb.n AS b_songs
             FROM pairs p JOIN n na ON na.album_id = p.a JOIN n nb ON nb.album_id = p.b
             WHERE p.shared * 100 >= 85 * max(na.n, nb.n)
               AND min(na.n, nb.n) * 100 >= 85 * max(na.n, nb.n)
               AND abs(na.ms - nb.ms) * 100 <= 5 * max(na.ms, nb.ms)
             ORDER BY p.a, p.b",
        )
        .fetch_all(&self.pool)
        .await?;
        let twins = Arc::new(twins);
        lists.album_twins = Some(Arc::clone(&twins));
        Ok(twins)
    }

    async fn artist_list(
        &self,
        sort: ArtistSort,
        show_collaborations: bool,
    ) -> Result<Arc<Listed<ArtistSummary>>> {
        let mut lists = self.lists().await?;
        if let Some(found) = lists.artists.get(&(show_collaborations, sort)) {
            return Ok(Arc::clone(found));
        }
        let sql = match (sort, show_collaborations) {
            (ArtistSort::Name, true) => concat!(
                "SELECT id, name, art_hash, track_count, about, genres, ",
                sort_key!("name"),
                artist_browse!(),
                " ORDER BY ",
                sort_key!("name")
            ),
            (ArtistSort::Name, false) => concat!(
                "SELECT id, name, art_hash, track_count, about, genres, ",
                sort_key!("name"),
                artist_browse!(),
                primary_artists!(),
                " ORDER BY ",
                sort_key!("name")
            ),
            (ArtistSort::Added, true) => concat!(
                "SELECT id, name, art_hash, track_count, about, genres, NULL",
                artist_browse!(),
                artists_by_added!()
            ),
            (ArtistSort::Added, false) => concat!(
                "SELECT id, name, art_hash, track_count, about, genres, NULL",
                artist_browse!(),
                primary_artists!(),
                artists_by_added!()
            ),
        };
        type Row = (
            i64,
            String,
            Option<String>,
            i64,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let mut browse = TimedBrowse::acquire(&self.pool).await?;
        let rows: std::result::Result<Vec<Row>, _> =
            sqlx::query_as(sql).fetch_all(&mut *browse.conn).await;
        browse.finish().await?;
        let (items, keys) = rows?
            .into_iter()
            .map(|(id, name, art_hash, track_count, about, genres, key)| {
                let artist = ArtistSummary {
                    id,
                    name,
                    art_hash,
                    track_count,
                    about,
                    genres,
                };
                (artist, key)
            })
            .unzip();
        let list = Arc::new(Listed {
            items,
            jumps: jumps(keys, false),
        });
        lists
            .artists
            .insert((show_collaborations, sort), Arc::clone(&list));
        Ok(list)
    }

    async fn album_list(&self, sort: AlbumSort, filter: AlbumFilter) -> Result<Arc<Listed<Album>>> {
        let mut lists = self.lists().await?;
        if let Some(found) = lists.albums.get(&(sort, filter)) {
            return Ok(Arc::clone(found));
        }
        let sql = match sort {
            AlbumSort::Name => concat!(
                "SELECT ",
                album_columns!(),
                ", ",
                sort_key!("al.title"),
                listed_albums!(),
                " AND (? = 'all' OR ",
                album_kind!(),
                " = ?)",
                " ORDER BY ",
                album_order!(name)
            ),
            AlbumSort::Year => concat!(
                "SELECT ",
                album_columns!(),
                ", CAST(al.year AS TEXT)",
                listed_albums!(),
                " AND (? = 'all' OR ",
                album_kind!(),
                " = ?)",
                " ORDER BY ",
                album_order!(newest)
            ),
            AlbumSort::Oldest => concat!(
                "SELECT ",
                album_columns!(),
                ", CAST(al.year AS TEXT)",
                listed_albums!(),
                " AND (? = 'all' OR ",
                album_kind!(),
                " = ?)",
                " ORDER BY ",
                album_order!(oldest)
            ),
            AlbumSort::Added => concat!(
                "SELECT ",
                album_columns!(),
                ", NULL",
                listed_albums!(),
                " AND (? = 'all' OR ",
                album_kind!(),
                " = ?)",
                " ORDER BY ",
                album_order!(added)
            ),
        };
        type Row = (
            i64,
            String,
            i64,
            String,
            Option<i64>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let rows: Vec<Row> = sqlx::query_as(sql)
            .bind(filter.as_str())
            .bind(filter.as_str())
            .fetch_all(&self.pool)
            .await?;
        let (items, keys) = rows
            .into_iter()
            .map(
                |(id, title, artist_id, artist, year, art_hash, genres, label, key)| {
                    let album = Album {
                        id,
                        title,
                        artist_id,
                        artist,
                        year,
                        art_hash,
                        genres,
                        label,
                        added: None,
                        first_year: None,
                    };
                    (album, key)
                },
            )
            .unzip();
        let list = Arc::new(Listed {
            items,
            jumps: jumps(keys, sort != AlbumSort::Name),
        });
        lists.albums.insert((sort, filter), Arc::clone(&list));
        Ok(list)
    }

    /// The order of every song. `Popular` follows plays and requests, not
    /// the library, so `tracks_page` works it out each time.
    async fn track_list(&self, sort: TrackSort) -> Result<Arc<Listed<i64>>> {
        let mut lists = self.lists().await?;
        if let Some(found) = lists.tracks.get(&sort) {
            return Ok(Arc::clone(found));
        }
        let sql = match sort {
            TrackSort::Title => concat!(
                "SELECT t.id, t.title FROM tracks t WHERE ",
                available!(),
                " ORDER BY ",
                track_order!(title)
            ),
            TrackSort::Artist => concat!(
                "SELECT t.id, ",
                sort_key!("coalesce(t.album_artist, t.artist)"),
                " FROM tracks t WHERE ",
                available!(),
                " ORDER BY ",
                track_order!(artist)
            ),
            TrackSort::Year => concat!(
                "SELECT t.id, CAST(t.year AS TEXT) FROM tracks t WHERE ",
                available!(),
                " ORDER BY ",
                track_order!(newest)
            ),
            TrackSort::Oldest => concat!(
                "SELECT t.id, CAST(t.year AS TEXT) FROM tracks t WHERE ",
                available!(),
                " ORDER BY ",
                track_order!(oldest)
            ),
            TrackSort::Added | TrackSort::Popular => concat!(
                "SELECT t.id, NULL FROM tracks t WHERE ",
                available!(),
                " ORDER BY t.added_at DESC, t.id DESC"
            ),
        };
        let rows: Vec<(i64, Option<String>)> = sqlx::query_as(sql).fetch_all(&self.pool).await?;
        let (items, keys) = rows.into_iter().unzip();
        let list = Arc::new(Listed {
            items,
            jumps: jumps(keys, matches!(sort, TrackSort::Year | TrackSort::Oldest)),
        });
        lists.tracks.insert(sort, Arc::clone(&list));
        Ok(list)
    }

    /// Artists with playable tracks, A to Z.
    pub async fn artists_page(&self, offset: i64, limit: i64) -> Result<Page<ArtistSummary>> {
        self.artists_page_filtered(ArtistSort::Name, true, offset, limit)
            .await
    }

    pub async fn artists_page_filtered(
        &self,
        sort: ArtistSort,
        show_collaborations: bool,
        offset: i64,
        limit: i64,
    ) -> Result<Page<ArtistSummary>> {
        let list = self.artist_list(sort, show_collaborations).await?;
        Ok(Page {
            items: list.page(offset, limit).to_vec(),
            total: list.total(),
        })
    }

    /// Albums with playable tracks, A to Z or newest first.
    pub async fn albums_page(
        &self,
        sort: AlbumSort,
        offset: i64,
        limit: i64,
    ) -> Result<Page<Album>> {
        self.albums_page_filtered(sort, AlbumFilter::All, offset, limit)
            .await
    }

    pub async fn albums_page_filtered(
        &self,
        sort: AlbumSort,
        filter: AlbumFilter,
        offset: i64,
        limit: i64,
    ) -> Result<Page<Album>> {
        let list = self.album_list(sort, filter).await?;
        Ok(Page {
            items: list.page(offset, limit).to_vec(),
            total: list.total(),
        })
    }

    /// All playable tracks in the given order.
    pub async fn tracks_page(
        &self,
        sort: TrackSort,
        offset: i64,
        limit: i64,
    ) -> Result<Page<Track>> {
        self.tracks_page_filtered(sort, LyricsFilter::All, offset, limit)
            .await
    }

    /// Playable tracks in the given order, only those with lyrics (or timed
    /// lyrics) when asked. Lyrics come in while the list is kept, so they're
    /// picked out of it each time (a few ms with `lyrics_words`/`lyrics_timed`).
    pub async fn tracks_page_filtered(
        &self,
        sort: TrackSort,
        lyrics: LyricsFilter,
        offset: i64,
        limit: i64,
    ) -> Result<Page<Track>> {
        self.tracks_page_picked(sort, lyrics, None, offset, limit)
            .await
    }

    /// Like `tracks_page_filtered`, and only songs from `from` when given:
    /// `here` for the library's own, else a linked server's id.
    pub async fn tracks_page_picked(
        &self,
        sort: TrackSort,
        lyrics: LyricsFilter,
        from: Option<&str>,
        offset: i64,
        limit: i64,
    ) -> Result<Page<Track>> {
        if lyrics != LyricsFilter::All || from.is_some() {
            let mut with: Option<std::collections::HashSet<i64>> = None;
            if lyrics != LyricsFilter::All {
                let sql = match lyrics {
                    LyricsFilter::Timed => "SELECT track_id FROM lyrics WHERE synced IS NOT NULL",
                    _ => {
                        "SELECT track_id FROM lyrics WHERE synced IS NOT NULL OR plain IS NOT NULL"
                    }
                };
                with = Some(
                    sqlx::query_scalar(sql)
                        .fetch_all(&self.pool)
                        .await?
                        .into_iter()
                        .collect(),
                );
            }
            if let Some(from) = from {
                let ids: Vec<i64> = if from == "here" {
                    sqlx::query_scalar("SELECT id FROM tracks WHERE linked = 0")
                        .fetch_all(&self.pool)
                        .await?
                } else {
                    sqlx::query_scalar("SELECT track_id FROM linked_tracks WHERE server_id = ?")
                        .bind(from)
                        .fetch_all(&self.pool)
                        .await?
                };
                with = Some(match with {
                    Some(lyrics) => ids.into_iter().filter(|id| lyrics.contains(id)).collect(),
                    None => ids.into_iter().collect(),
                });
            }
            let with = with.unwrap_or_default();
            // Popular isn't kept as a list; newest first stands in for its
            // order among songs with lyrics.
            let order = if sort == TrackSort::Popular {
                TrackSort::Added
            } else {
                sort
            };
            let list = self.track_list(order).await?;
            let shown = Listed {
                items: list
                    .items
                    .iter()
                    .copied()
                    .filter(|id| with.contains(id))
                    .collect(),
                jumps: Vec::new(),
            };
            let page = shown.page(offset, limit);
            let total = shown.total();
            return Ok(Page {
                items: self.tracks_by_ids(page).await?,
                total,
            });
        }
        if sort == TrackSort::Popular {
            let items = sqlx::query_as(concat!(
                "SELECT ",
                track_columns!(),
                " FROM tracks t WHERE ",
                available!(),
                " ORDER BY (SELECT count(*) FROM request_events r WHERE r.track_id = t.id) DESC,
                           (SELECT count(*) FROM play_events p WHERE p.track_id = t.id) +
                           (SELECT count(*) FROM go_plays g WHERE g.track_id = t.id AND g.skipped = 0) DESC,
                           t.title COLLATE NOCASE LIMIT ? OFFSET ?"
            ))
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?;
            return Ok(Page {
                items,
                total: self.track_count().await?,
            });
        }
        let list = self.track_list(sort).await?;
        Ok(Page {
            items: self.tracks_by_ids(list.page(offset, limit)).await?,
            total: list.total(),
        })
    }

    /// Where each letter starts in the artist list.
    pub async fn artist_jumps(&self) -> Result<Vec<Jump>> {
        self.artist_jumps_filtered(ArtistSort::Name, true).await
    }

    pub async fn artist_jumps_filtered(
        &self,
        sort: ArtistSort,
        show_collaborations: bool,
    ) -> Result<Vec<Jump>> {
        Ok(self
            .artist_list(sort, show_collaborations)
            .await?
            .jumps
            .clone())
    }

    /// Where each letter (or year) starts in the album list.
    pub async fn album_jumps(&self, sort: AlbumSort) -> Result<Vec<Jump>> {
        self.album_jumps_filtered(sort, AlbumFilter::All).await
    }

    pub async fn album_jumps_filtered(
        &self,
        sort: AlbumSort,
        filter: AlbumFilter,
    ) -> Result<Vec<Jump>> {
        Ok(self.album_list(sort, filter).await?.jumps.clone())
    }

    /// Where each letter (or year) starts in the song list; none for the
    /// sorts that aren't by name or year.
    pub async fn track_jumps(&self, sort: TrackSort) -> Result<Vec<Jump>> {
        if matches!(sort, TrackSort::Added | TrackSort::Popular) {
            return Ok(Vec::new());
        }
        Ok(self.track_list(sort).await?.jumps.clone())
    }

    /// Search-as-you-type over tracks, albums, and artists. Every word must
    /// match the start of a word in the indexed fields. Names that begin with
    /// exactly the words typed come first, shortest first: "S&M" also matches
    /// everything with a word starting with S and one starting with M, which
    /// would otherwise bury the song called that.
    pub async fn search(&self, query: &str, limit: i64) -> Result<SearchResults> {
        let Some(fts) = fts_query(query) else {
            return Ok(SearchResults::default());
        };
        let starts = fts_starts_with(query).unwrap_or_default();
        // Title matches rank above artist/album matches, genre lowest.
        let tracks = sqlx::query_as(concat!(
            "SELECT ",
            track_columns!(),
            " FROM tracks_fts f JOIN tracks t ON t.id = f.rowid
             LEFT JOIN (SELECT rowid AS named FROM tracks_fts WHERE tracks_fts MATCH 'title : ' || ?) e
               ON e.named = t.id
             WHERE tracks_fts MATCH ? AND ",
            available!(),
            "
             ORDER BY e.named IS NULL,
                      CASE WHEN e.named IS NOT NULL THEN length(t.title) END,
                      bm25(tracks_fts, 10.0, 5.0, 4.0, 3.0, 1.0)
             LIMIT ?"
        ))
        .bind(&starts)
        .bind(&fts)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        let albums = sqlx::query_as(concat!(
            "SELECT ",
            album_columns!(),
            " FROM albums_fts f
             JOIN albums al ON al.id = f.rowid
             JOIN artists ar ON ar.id = al.artist_id
             LEFT JOIN (SELECT rowid AS named FROM albums_fts WHERE albums_fts MATCH 'title : ' || ?) e
               ON e.named = al.id
             WHERE albums_fts MATCH ?
               AND EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = al.id AND ",
            available!(),
            ")
             ORDER BY e.named IS NULL,
                      CASE WHEN e.named IS NOT NULL THEN length(al.title) END,
                      bm25(albums_fts, 5.0, 1.0)
             LIMIT ?"
        ))
        .bind(&starts)
        .bind(&fts)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        let artists = sqlx::query_as(concat!(
            "SELECT ar.id, ar.name, ar.art_hash FROM artists_fts f JOIN artists ar ON ar.id = f.rowid
             LEFT JOIN (SELECT rowid AS named FROM artists_fts WHERE artists_fts MATCH 'name : ' || ?) e
               ON e.named = ar.id
             WHERE artists_fts MATCH ?
               AND EXISTS (SELECT 1 FROM tracks t WHERE t.id IN ",
            artist_songs!("ar.id"),
            " AND ",
            available!(),
            ")
             ORDER BY e.named IS NULL,
                      CASE WHEN e.named IS NOT NULL THEN length(ar.name) END,
                      bm25(artists_fts)
             LIMIT ?"
        ))
        .bind(&starts)
        .bind(&fts)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(SearchResults {
            tracks,
            albums,
            artists,
        })
    }
}

/// The words typed as one phrase at the start of a column, for FTS5 once a
/// column filter goes in front. Same splitting as [`fts_query`].
pub(super) fn fts_starts_with(input: &str) -> Option<String> {
    let words: Vec<&str> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    (!words.is_empty()).then(|| format!("^ \"{}\"", words.join(" ")))
}

/// Turns user input into an FTS5 prefix query: each word becomes a quoted
/// prefix term, all required. Splits on the same characters the unicode61
/// tokenizer does, so "AC/DC" searches for "ac" and "dc".
pub(super) fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}
