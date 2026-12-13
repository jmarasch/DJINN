//! Artist and album info from the internet (opt-in). Everything found is
//! downloaded into the local art cache; nothing is loaded from these
//! services when someone browses.
//!
//! - Deezer (no key): artist photos.
//! - Wikipedia (no key): artist bios.
//! - MusicBrainz (no key, but the host must give a contact, as its rules
//!   ask): exact artist and album identities and genres. Through its links
//!   to Wikidata: the artist's exact Wikipedia page, and a free-licensed
//!   photo on Wikimedia Commons when Deezer has none. Album covers come from
//!   the Cover Art Archive.
//!
//! Matching is deliberately strict: a wrong photo or someone else's bio is
//! worse than none. When several MusicBrainz artists share a name, one of
//! our own song titles must appear in their catalog.

use std::collections::HashMap;
use std::time::Duration;

use djinn_store::{ArtistInfo, ArtistPicture, PictureSource, Store};
use serde::Deserialize;
use tokio::time::Instant;

use crate::art::{self, simplify};
use crate::LibraryError;

const USER_AGENT: &str = concat!(
    "DJINN/",
    env!("CARGO_PKG_VERSION"),
    " (self-hosted party jukebox)"
);
/// Pause between artists, to be polite to Deezer and Wikipedia.
const PAUSE: Duration = Duration::from_millis(600);
/// MusicBrainz allows one request per second.
const MUSICBRAINZ_INTERVAL: Duration = Duration::from_millis(1100);
/// Longest wait honored when a service asks us to slow down.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(10);
/// Genres kept per artist or album.
const MAX_GENRES: usize = 5;
/// Pictures downloaded at once.
const PICTURES_AT_ONCE: usize = 4;
/// Words in a Wikipedia description that mean the page is about a musician.
const MUSIC_WORDS: &[&str] = &[
    "music",
    "musician",
    "band",
    "singer",
    "rapper",
    "dj",
    "duo",
    "trio",
    "group",
    "producer",
    "composer",
    "songwriter",
    "vocalist",
    "guitarist",
    "pianist",
    "drummer",
    "orchestra",
    "ensemble",
    "choir",
    "record",
];

#[derive(Clone, Debug, Default)]
pub struct LookupOptions {
    /// Look everything up again, not just new or stale entries.
    pub force: bool,
    /// Artist photos (Deezer, Wikimedia Commons) and bios (Wikipedia).
    pub photos_and_bios: bool,
    /// Contact (email or website) sent to MusicBrainz. MusicBrainz lookups
    /// only run when this is set.
    pub musicbrainz_contact: Option<String>,
    pub picture_options: PictureOptions,
}

#[derive(Clone, Debug)]
pub struct PictureOptions {
    pub max_count: usize,
    /// Zero means no per-artist byte cap.
    pub max_bytes: u64,
    pub max_edge: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub deezer: bool,
    pub wikipedia: bool,
    pub commons: bool,
    pub fanart_key: Option<String>,
    pub audiodb_key: Option<String>,
}

impl Default for PictureOptions {
    fn default() -> Self {
        Self {
            max_count: 8,
            max_bytes: 20 * 1024 * 1024,
            max_edge: 1920,
            min_width: 800,
            min_height: 450,
            deezer: true,
            wikipedia: true,
            commons: true,
            fanart_key: None,
            audiodb_key: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LookupSummary {
    /// Artists every service answered for.
    pub checked: usize,
    pub photos: usize,
    pub bios: usize,
    /// Album covers found (MusicBrainz only).
    pub covers: usize,
    /// Artists and albums that got genres (MusicBrainz only).
    pub genres: usize,
}

/// Looks up artists (and, with MusicBrainz, albums) that haven't been
/// looked up yet (new ones, or ones whose lookup failed), or every one with
/// `force`. Then refreshes which pictures are shown.
pub async fn lookup_artists(
    store: &Store,
    art_dir: &std::path::Path,
    options: &LookupOptions,
) -> Result<LookupSummary, LibraryError> {
    let mut services = Services::new(options.musicbrainz_contact.as_deref())?;
    if !options.photos_and_bios && services.musicbrainz.is_none() {
        return Ok(LookupSummary::default());
    }
    // Without `force`, only never-checked ones (no check time is older
    // than the oldest possible time).
    let older_than = if options.force { i64::MAX } else { i64::MIN };
    let mut summary = LookupSummary::default();

    for artist in store.artists_for_info_lookup(older_than).await? {
        let titles: Vec<&str> = artist.sample_titles.lines().collect();
        let mut failed = false;

        let mb = services.musicbrainz_artist(&artist.name, &titles).await;
        failed |= mb.failed();
        let mb = mb.found();
        // Wikidata only leads to photos and bios.
        let wikidata_id = mb.as_ref().and_then(|a| a.wikidata.as_deref());
        let wikidata = match wikidata_id.filter(|_| {
            options.photos_and_bios
                && (options.picture_options.commons || options.picture_options.wikipedia)
        }) {
            Some(id) => {
                let found = services.wikidata(id).await;
                failed |= found.failed();
                found.found()
            }
            None => None,
        };

        let mut info = ArtistInfo::default();
        // Artists with a picture in their own folder don't need a photo.
        if options.photos_and_bios && !artist.has_folder_art {
            let deezer = if options.picture_options.deezer {
                services.deezer_photo(&artist.name).await
            } else {
                Fetch::NotFound
            };
            match deezer {
                Fetch::Found(bytes) => {
                    info.photo =
                        art::prepare_artist_image(&bytes, 0, 0, options.picture_options.max_edge)
                            .ok()
                            .flatten()
                            .and_then(|image| art::store(art_dir, &image).ok());
                }
                Fetch::NotFound => {
                    if let Some(file) = wikidata
                        .as_ref()
                        .and_then(|w| w.image.as_deref())
                        .filter(|_| options.picture_options.commons)
                    {
                        let photo = services.commons_photo(file).await;
                        failed |= photo.failed();
                        if let Some(photo) = photo.found() {
                            info.photo = art::prepare_artist_image(
                                &photo.bytes,
                                0,
                                0,
                                options.picture_options.max_edge,
                            )
                            .ok()
                            .flatten()
                            .and_then(|image| art::store(art_dir, &image).ok());
                            info.photo_credit = Some(photo.credit);
                            info.photo_credit_url = Some(photo.page);
                        }
                    }
                }
                Fetch::Failed => failed = true,
            }
        }
        // MusicBrainz's link to the exact page beats searching by name.
        if options.photos_and_bios && options.picture_options.wikipedia {
            let bio = match wikidata.as_ref().and_then(|w| w.enwiki.as_deref()) {
                Some(title) => services.wikipedia_summary(title).await,
                None => services.wikipedia_bio(&artist.name).await,
            };
            failed |= bio.failed();
            (info.bio, info.bio_url) = bio.found().unzip();
        }
        if let Some(mb) = mb {
            info.genres = mb.genres;
            info.mbid = Some(mb.mbid);
        }
        info.commons_category = wikidata.as_ref().and_then(|w| w.commons_category.clone());
        info.checked = !failed;

        summary.checked += usize::from(info.checked);
        summary.photos += usize::from(info.photo.is_some());
        summary.bios += usize::from(info.bio.is_some());
        summary.genres += usize::from(info.genres.is_some());
        store.save_artist_info(artist.id, &info).await?;
        tokio::time::sleep(PAUSE).await;
    }

    if services.musicbrainz.is_some() {
        for album in store.albums_for_info_lookup(older_than).await? {
            let mb = services
                .musicbrainz_album(&album.title, &album.artist)
                .await;
            let mut failed = mb.failed();
            let mb = mb.found();
            let mut cover = None;
            if let (Some(mb), true) = (&mb, album.needs_cover) {
                match services.cover_art(&mb.mbid).await {
                    Fetch::Found(bytes) => {
                        cover = art::prepare_artist_image(
                            &bytes,
                            0,
                            0,
                            options.picture_options.max_edge,
                        )
                        .ok()
                        .flatten()
                        .and_then(|image| art::store(art_dir, &image).ok());
                    }
                    Fetch::NotFound => {}
                    Fetch::Failed => failed = true,
                }
            }
            summary.covers += usize::from(cover.is_some());
            summary.genres += usize::from(mb.as_ref().is_some_and(|m| m.genres.is_some()));
            store
                .save_album_info(
                    album.id,
                    cover.as_deref(),
                    mb.as_ref().map(|m| m.mbid.as_str()),
                    mb.as_ref().and_then(|m| m.genres.as_deref()),
                    mb.as_ref().and_then(|m| m.first_year),
                    !failed,
                )
                .await?;
        }
    }

    store.refresh_artwork().await?;
    Ok(summary)
}

/// Asks MusicBrainz for albums' genres, for the genre sources
/// (`genre_sources`), with the same strict matching and pacing as the
/// album lookups.
pub struct MusicBrainzGenres(Services);

/// One genre source's answer: found (what it matched and its genres), not
/// found, or the request failed (asked again next time).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenreFetch {
    Found {
        matched: String,
        genres: Vec<String>,
    },
    NotFound,
    Failed(String),
    /// The source refuses every request (a wrong token, an account it
    /// needs): this run stops asking it.
    Unavailable(String),
}

impl MusicBrainzGenres {
    pub fn new(contact: &str) -> Result<Self, LibraryError> {
        Ok(Self(Services::new(Some(contact))?))
    }

    pub async fn album(&mut self, title: &str, artist: &str) -> GenreFetch {
        match self.0.musicbrainz_album(title, artist).await {
            Fetch::Found(album) => GenreFetch::Found {
                matched: album.mbid,
                genres: album
                    .genres
                    .unwrap_or_default()
                    .split(',')
                    .map(|g| g.trim().to_owned())
                    .filter(|g| !g.is_empty())
                    .collect(),
            },
            Fetch::NotFound => GenreFetch::NotFound,
            Fetch::Failed => GenreFetch::Failed("MusicBrainz didn't answer".into()),
        }
    }
}

/// Artist photos from enabled providers. A failed source is retried later.
pub async fn artist_pictures(
    source: &PictureSource,
    art_dir: &std::path::Path,
    options: &PictureOptions,
) -> Result<Option<Vec<ArtistPicture>>, LibraryError> {
    let services = Services::new(None)?;
    let mut pictures = Vec::new();
    let mut failed = false;
    if options.commons {
        if let Some(category) = source.commons_category.as_deref() {
            match services.category_photos(category, art_dir, options).await {
                Fetch::Found(found) => pictures.extend(found),
                Fetch::Failed => failed = true,
                Fetch::NotFound => {}
            }
        }
    }
    if pictures.len() < options.max_count {
        let candidates = if let (Some(mbid), Some(key)) = (&source.mbid, &options.fanart_key) {
            services.fanart_photos(mbid, key).await
        } else {
            Fetch::NotFound
        };
        match candidates {
            Fetch::Found(found) => {
                services
                    .store_source_photos(found, art_dir, options, &mut pictures)
                    .await
            }
            Fetch::Failed => failed = true,
            Fetch::NotFound => {}
        }
    }
    if pictures.len() < options.max_count {
        let candidates = if let Some(key) = &options.audiodb_key {
            services
                .audiodb_photos(&source.name, source.mbid.as_deref(), key)
                .await
        } else {
            Fetch::NotFound
        };
        match candidates {
            Fetch::Found(found) => {
                services
                    .store_source_photos(found, art_dir, options, &mut pictures)
                    .await
            }
            Fetch::Failed => failed = true,
            Fetch::NotFound => {}
        }
    }
    Ok(if pictures.is_empty() && failed {
        None
    } else {
        Some(pictures)
    })
}

/// The outcome of asking a service: found it, it has nothing, or the
/// request failed (worth retrying later).
enum Fetch<T> {
    Found(T),
    NotFound,
    Failed,
}

impl<T> Fetch<T> {
    fn failed(&self) -> bool {
        matches!(self, Fetch::Failed)
    }

    fn found(self) -> Option<T> {
        match self {
            Fetch::Found(value) => Some(value),
            _ => None,
        }
    }

    fn from_option(value: Option<Option<T>>) -> Self {
        match value {
            Some(Some(value)) => Fetch::Found(value),
            Some(None) => Fetch::NotFound,
            None => Fetch::Failed,
        }
    }
}

struct MusicBrainz {
    client: reqwest::Client,
    next_request: Instant,
}

struct Services {
    web: reqwest::Client,
    musicbrainz: Option<MusicBrainz>,
}

struct SourcePhoto {
    url: String,
    credit: String,
    page: String,
    source: String,
}

fn trusted_image_url(url: &str, host: &str) -> bool {
    reqwest::Url::parse(url)
        .is_ok_and(|parsed| parsed.scheme() == "https" && parsed.host_str() == Some(host))
}

impl Services {
    async fn fanart_photos(&self, mbid: &str, key: &str) -> Fetch<Vec<SourcePhoto>> {
        let url = format!("https://webservice.fanart.tv/v3.2/music/{mbid}");
        let Some(data) =
            get_json::<serde_json::Value>(self.web.get(url).query(&[("api_key", key)])).await
        else {
            return Fetch::Failed;
        };
        let found = data["artistbackground"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let url = entry["url"].as_str()?;
                trusted_image_url(url, "assets.fanart.tv").then_some((url, entry))
            })
            .map(|(url, entry)| SourcePhoto {
                url: url.to_owned(),
                credit: entry["copyright"]
                    .as_str()
                    .filter(|value| !value.eq_ignore_ascii_case("unknown"))
                    .map(|value| format!("{value} via fanart.tv"))
                    .unwrap_or_else(|| "fanart.tv contributor".into()),
                page: entry["copyright_link"]
                    .as_str()
                    .filter(|link| link.starts_with("https://"))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("https://fanart.tv/artist/{mbid}/")),
                source: "fanart".into(),
            })
            .collect();
        Fetch::Found(found)
    }

    async fn audiodb_photos(
        &self,
        name: &str,
        mbid: Option<&str>,
        key: &str,
    ) -> Fetch<Vec<SourcePhoto>> {
        let url = format!("https://www.theaudiodb.com/api/v1/json/{key}/search.php");
        let Some(data) =
            get_json::<serde_json::Value>(self.web.get(url).query(&[("s", name)])).await
        else {
            return Fetch::Failed;
        };
        let Some(artists) = data["artists"].as_array() else {
            return Fetch::NotFound;
        };
        let matches: Vec<_> = artists
            .iter()
            .filter(|artist| {
                artist["strArtist"]
                    .as_str()
                    .is_some_and(|found| found.eq_ignore_ascii_case(name))
                    && mbid.is_none_or(|id| {
                        artist["strMusicBrainzID"]
                            .as_str()
                            .is_some_and(|found| found.eq_ignore_ascii_case(id))
                    })
            })
            .collect();
        let [artist] = matches.as_slice() else {
            return Fetch::NotFound;
        };
        let page = artist["idArtist"]
            .as_str()
            .map(|id| format!("https://www.theaudiodb.com/artist/{id}"))
            .unwrap_or_else(|| "https://www.theaudiodb.com/".into());
        let found = [
            "strArtistFanart",
            "strArtistFanart2",
            "strArtistFanart3",
            "strArtistFanart4",
            "strArtistWideThumb",
            "strArtistThumb",
        ]
        .into_iter()
        .filter_map(|field| artist[field].as_str())
        .filter(|url| trusted_image_url(url, "www.theaudiodb.com"))
        .map(|url| SourcePhoto {
            url: url.to_owned(),
            credit: "TheAudioDB contributor".into(),
            page: page.clone(),
            source: "audiodb".into(),
        })
        .collect();
        Fetch::Found(found)
    }

    async fn store_source_photos(
        &self,
        candidates: Vec<SourcePhoto>,
        art_dir: &std::path::Path,
        options: &PictureOptions,
        pictures: &mut Vec<ArtistPicture>,
    ) {
        let mut used: u64 = pictures
            .iter()
            .filter_map(|p| art::path(art_dir, &p.art_hash))
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum();
        for photo in candidates {
            if pictures.len() >= options.max_count {
                break;
            }
            let Some(response) = send(self.web.get(&photo.url)).await else {
                continue;
            };
            if response
                .content_length()
                .is_some_and(|n| n > 20 * 1024 * 1024)
            {
                continue;
            }
            let Ok(bytes) = crate::fetch::body(response, crate::fetch::MAX_IMAGE).await else {
                continue;
            };
            if bytes.len() > 20 * 1024 * 1024 {
                continue;
            }
            let Ok(Some(image)) = art::prepare_artist_image(
                &bytes,
                options.min_width,
                options.min_height,
                options.max_edge,
            ) else {
                continue;
            };
            if options.max_bytes > 0 && used.saturating_add(image.len() as u64) > options.max_bytes
            {
                continue;
            }
            if let Ok(hash) = art::store(art_dir, &image) {
                if pictures.iter().any(|p| p.art_hash == hash) {
                    continue;
                }
                used += image.len() as u64;
                pictures.push(ArtistPicture {
                    art_hash: hash,
                    credit: photo.credit,
                    credit_url: photo.page,
                    source: photo.source,
                    remote_url: None,
                });
            }
        }
    }

    fn new(contact: Option<&str>) -> Result<Self, LibraryError> {
        // reqwest is built without a default TLS provider; use ring.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let build = |agent: &str| {
            reqwest::Client::builder()
                .user_agent(agent)
                .timeout(Duration::from_secs(15))
                .redirect(crate::fetch::redirects())
                .build()
                .map_err(|e| LibraryError::Task(format!("http client: {e}")))
        };
        let musicbrainz = match contact.map(str::trim).filter(|c| !c.is_empty()) {
            // MusicBrainz asks for "Application/version ( contact )".
            Some(contact) => Some(MusicBrainz {
                client: build(&format!(
                    "DJINN/{} ( {contact} )",
                    env!("CARGO_PKG_VERSION")
                ))?,
                next_request: Instant::now(),
            }),
            None => None,
        };
        Ok(Self {
            web: build(USER_AGENT)?,
            musicbrainz,
        })
    }

    /// A MusicBrainz web service call, spaced to the rate limit.
    async fn musicbrainz_get<T: serde::de::DeserializeOwned>(
        &mut self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Option<T> {
        let mb = self.musicbrainz.as_mut()?;
        tokio::time::sleep_until(mb.next_request).await;
        mb.next_request = Instant::now() + MUSICBRAINZ_INTERVAL;
        let request = mb
            .client
            .get(format!("https://musicbrainz.org/ws/2/{path}"))
            .query(query)
            .query(&[("fmt", "json")]);
        get_json(request).await
    }

    async fn musicbrainz_artist(&mut self, name: &str, titles: &[&str]) -> Fetch<MbArtist> {
        if self.musicbrainz.is_none() {
            return Fetch::NotFound;
        }
        let query = format!("artist:{}", lucene_phrase(name));
        let Some(search) = self
            .musicbrainz_get::<MbArtistSearch>("artist", &[("query", &query), ("limit", "10")])
            .await
        else {
            return Fetch::Failed;
        };
        let candidates = exact_artists(&search.artists, name);
        let chosen = match candidates.as_slice() {
            [] => return Fetch::NotFound,
            [only] if only.score >= 90 => Some(only.id.clone()),
            // Several artists share the name: the one with our songs.
            _ => {
                let mut verified = None;
                for candidate in candidates.iter().take(3) {
                    match self.has_recording(&candidate.id, titles).await {
                        Some(true) => {
                            verified = Some(candidate.id.clone());
                            break;
                        }
                        Some(false) => {}
                        None => return Fetch::Failed,
                    }
                }
                verified
            }
        };
        let Some(mbid) = chosen else {
            return Fetch::NotFound;
        };
        let path = format!("artist/{mbid}");
        let Some(detail) = self
            .musicbrainz_get::<MbArtistDetail>(&path, &[("inc", "url-rels+genres")])
            .await
        else {
            return Fetch::Failed;
        };
        Fetch::Found(MbArtist {
            genres: top_genres(&detail.genres),
            wikidata: detail.relations.iter().find_map(|r| {
                (r.kind == "wikidata")
                    .then(|| {
                        r.url
                            .as_ref()?
                            .resource
                            .rsplit('/')
                            .next()
                            .map(str::to_owned)
                    })
                    .flatten()
            }),
            mbid,
        })
    }

    /// Whether MusicBrainz lists one of `titles` by this artist. `None` if
    /// the request failed.
    async fn has_recording(&mut self, mbid: &str, titles: &[&str]) -> Option<bool> {
        let Some(title) = titles.first() else {
            return Some(false);
        };
        let query = format!("arid:{mbid} AND recording:{}", lucene_phrase(title));
        let result: MbCount = self
            .musicbrainz_get("recording", &[("query", &query), ("limit", "1")])
            .await?;
        Some(result.count > 0)
    }

    async fn musicbrainz_album(&mut self, title: &str, artist: &str) -> Fetch<MbAlbum> {
        let query = format!(
            "releasegroup:{} AND artist:{}",
            lucene_phrase(title),
            lucene_phrase(artist)
        );
        let Some(search) = self
            .musicbrainz_get::<MbGroupSearch>("release-group", &[("query", &query), ("limit", "5")])
            .await
        else {
            return Fetch::Failed;
        };
        let Some(group) = pick_group(&search.groups, title, artist) else {
            return Fetch::NotFound;
        };
        let mbid = group.id.clone();
        let path = format!("release-group/{mbid}");
        let Some(detail) = self
            .musicbrainz_get::<MbGroupDetail>(&path, &[("inc", "genres")])
            .await
        else {
            return Fetch::Failed;
        };
        Fetch::Found(MbAlbum {
            genres: top_genres(&detail.genres),
            first_year: first_year(detail.first_release_date.as_deref()),
            mbid,
        })
    }

    /// The front cover from the Cover Art Archive, 500 pixels wide.
    async fn cover_art(&self, release_group: &str) -> Fetch<Vec<u8>> {
        let url = format!("https://coverartarchive.org/release-group/{release_group}/front-500");
        let response = match self.web.get(url).send().await {
            Ok(response) => response,
            Err(_) => return Fetch::Failed,
        };
        match response.status() {
            s if s.is_success() => {
                match crate::fetch::body(response, crate::fetch::MAX_IMAGE).await {
                    Ok(bytes) if art::mime_type(&bytes).starts_with("image/") => {
                        Fetch::Found(bytes.to_vec())
                    }
                    Ok(_) => Fetch::NotFound,
                    Err(_) => Fetch::Failed,
                }
            }
            reqwest::StatusCode::NOT_FOUND => Fetch::NotFound,
            _ => Fetch::Failed,
        }
    }

    /// The artist's English Wikipedia page title and Commons image.
    async fn wikidata(&self, id: &str) -> Fetch<Wikidata> {
        let url = format!("https://www.wikidata.org/wiki/Special:EntityData/{id}.json");
        let Some(response) = get_json::<WdResponse>(self.web.get(url)).await else {
            return Fetch::Failed;
        };
        let Some(entity) = response.entities.into_values().next() else {
            return Fetch::NotFound;
        };
        let claim = |property: &str| {
            entity
                .claims
                .get(property)
                .and_then(|claims| claims.first())
                .and_then(|claim| claim.mainsnak.datavalue.as_ref())
                .and_then(|value| value.value.as_str().map(str::to_owned))
        };
        Fetch::Found(Wikidata {
            enwiki: entity.sitelinks.get("enwiki").map(|s| s.title.clone()),
            image: claim("P18"),
            commons_category: claim("P373"),
        })
    }

    /// A Commons photo, 500 pixels wide, with its author and license.
    async fn commons_photo(&self, file: &str) -> Fetch<CommonsPhoto> {
        let title = format!("File:{file}");
        let info: Option<CommonsQuery> = get_json(
            self.web
                .get("https://commons.wikimedia.org/w/api.php")
                .query(&[
                    ("action", "query"),
                    ("titles", &title),
                    ("prop", "imageinfo"),
                    ("iiprop", "extmetadata|url"),
                    ("iiurlwidth", "500"),
                    ("format", "json"),
                ]),
        )
        .await;
        let Some(info) = info else {
            return Fetch::Failed;
        };
        let Some(image) = info
            .query
            .pages
            .into_values()
            .find_map(|p| p.imageinfo.into_iter().next())
        else {
            return Fetch::NotFound;
        };
        let credit = image.credit();
        let (Some(url), Some(page)) = (image.thumburl, image.descriptionurl) else {
            return Fetch::NotFound;
        };
        if !crate::fetch::on_host(&url, "upload.wikimedia.org") {
            return Fetch::NotFound;
        }
        let Some(response) = send(self.web.get(url)).await else {
            return Fetch::Failed;
        };
        match crate::fetch::body(response, crate::fetch::MAX_IMAGE).await {
            Ok(bytes) if art::mime_type(&bytes).starts_with("image/") => {
                Fetch::Found(CommonsPhoto {
                    bytes: bytes.to_vec(),
                    credit,
                    page,
                })
            }
            Ok(_) => Fetch::NotFound,
            Err(_) => Fetch::Failed,
        }
    }

    /// Photos from a Commons category (JPEGs big enough for a TV), in
    /// name order, downloaded TV-sized into `art_dir`.
    async fn category_photos(
        &self,
        category: &str,
        art_dir: &std::path::Path,
        options: &PictureOptions,
    ) -> Fetch<Vec<ArtistPicture>> {
        let title = format!("Category:{category}");
        let max_width = options.max_edge.to_string();
        let list: Option<CommonsQuery> = get_json(
            self.web
                .get("https://commons.wikimedia.org/w/api.php")
                .query(&[
                    ("action", "query"),
                    ("generator", "categorymembers"),
                    ("gcmtitle", &title),
                    ("gcmtype", "file"),
                    ("gcmlimit", "50"),
                    ("prop", "imageinfo"),
                    ("iiprop", "extmetadata|url|mime|size"),
                    ("iiurlwidth", max_width.as_str()),
                    ("format", "json"),
                ]),
        )
        .await;
        let Some(list) = list else {
            return Fetch::Failed;
        };
        let mut pages: Vec<CommonsPage> = list.query.pages.into_values().collect();
        pages.sort_by(|a, b| a.title.cmp(&b.title));
        let candidates: Vec<(String, String, String)> = pages
            .into_iter()
            .filter_map(|p| p.imageinfo.into_iter().next())
            .filter(|i| {
                i.mime == "image/jpeg"
                    && i.width >= u64::from(options.min_width)
                    && i.height >= u64::from(options.min_height)
            })
            .filter_map(|i| {
                let credit = i.credit();
                Some((i.thumburl?, credit, i.descriptionurl?))
            })
            .filter(|(url, ..)| crate::fetch::on_host(url, "upload.wikimedia.org"))
            .take(options.max_count)
            .collect();
        // A few at a time: the images come from Commons' file servers, not
        // its API, and the first request for a size makes it on the spot.
        let mut pictures = Vec::new();
        let mut failed = false;
        let mut used = 0_u64;
        for chunk in candidates.chunks(PICTURES_AT_ONCE) {
            let mut jobs = tokio::task::JoinSet::new();
            for (i, (url, credit, page)) in chunk.iter().cloned().enumerate() {
                let request = self.web.get(url);
                jobs.spawn(async move {
                    let bytes = match send(request).await {
                        Some(response) => crate::fetch::body(response, crate::fetch::MAX_IMAGE)
                            .await
                            .ok(),
                        None => None,
                    };
                    (i, bytes, credit, page)
                });
            }
            let mut done = jobs.join_all().await;
            done.sort_by_key(|(i, ..)| *i);
            for (_, bytes, credit, page) in done {
                let Some(bytes) = bytes else {
                    failed = true;
                    continue;
                };
                if !art::mime_type(&bytes).starts_with("image/") {
                    continue;
                }
                let Ok(Some(image)) = art::prepare_artist_image(
                    &bytes,
                    options.min_width,
                    options.min_height,
                    options.max_edge,
                ) else {
                    continue;
                };
                if options.max_bytes > 0
                    && used.saturating_add(image.len() as u64) > options.max_bytes
                {
                    continue;
                }
                if let Ok(art_hash) = art::store(art_dir, &image) {
                    used += image.len() as u64;
                    pictures.push(ArtistPicture {
                        art_hash,
                        credit,
                        credit_url: page,
                        source: "commons".into(),
                        remote_url: None,
                    });
                }
            }
        }
        // Some found is good enough; none because of errors is worth a retry.
        if pictures.is_empty() && failed {
            return Fetch::Failed;
        }
        Fetch::Found(pictures)
    }

    /// The photo of the best-known Deezer artist with exactly this name.
    async fn deezer_photo(&self, name: &str) -> Fetch<Vec<u8>> {
        let search: Option<DeezerSearch> = get_json(
            self.web
                .get("https://api.deezer.com/search/artist")
                .query(&[("q", name), ("limit", "10")]),
        )
        .await;
        let Some(search) = search else {
            return Fetch::Failed;
        };
        let Some(url) = pick_deezer(&search.data, name) else {
            return Fetch::NotFound;
        };
        let mut answer = None;
        for url in deezer_picture_urls(url) {
            if !crate::fetch::on_host(&url, "dzcdn.net") {
                continue;
            }
            if let Some(response) = send(self.web.get(&url)).await {
                answer = Some(response);
                break;
            }
        }
        let Some(response) = answer else {
            return Fetch::Failed;
        };
        match crate::fetch::body(response, crate::fetch::MAX_IMAGE).await {
            Ok(bytes) if art::mime_type(&bytes).starts_with("image/") => Fetch::Found(bytes),
            Ok(_) => Fetch::NotFound,
            Err(_) => Fetch::Failed,
        }
    }

    /// The artist's English Wikipedia intro, found by searching titles.
    async fn wikipedia_bio(&self, name: &str) -> Fetch<(String, String)> {
        let search: Option<WikiSearch> = get_json(
            self.web
                .get("https://en.wikipedia.org/w/rest.php/v1/search/title")
                .query(&[("q", name), ("limit", "10")]),
        )
        .await;
        let Some(search) = search else {
            return Fetch::Failed;
        };
        let Some(page) = pick_wikipedia(&search.pages, name) else {
            return Fetch::NotFound;
        };
        let key = page.key.clone();
        self.wikipedia_summary(&key).await
    }

    /// The intro of a known Wikipedia page, and its address.
    async fn wikipedia_summary(&self, title: &str) -> Fetch<(String, String)> {
        let url = format!(
            "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
            urlencode(&title.replace(' ', "_"))
        );
        Fetch::from_option(get_json::<WikiSummary>(self.web.get(url)).await.map(|s| {
            (s.kind == "standard" && !s.extract.is_empty())
                .then_some((s.extract, s.content_urls.desktop.page))
        }))
    }
}

/// Sends a request, retrying once if the service is busy (429 or 5xx).
async fn send(request: reqwest::RequestBuilder) -> Option<reqwest::Response> {
    // Busy spells (MusicBrainz's "server is busy") can outlast one retry.
    let mut request = request;
    for attempt in 1u64..=3 {
        let retry = request.try_clone();
        let response = request.send().await.ok()?;
        let status = response.status();
        if status.is_success() {
            return Some(response);
        }
        if status != reqwest::StatusCode::TOO_MANY_REQUESTS && !status.is_server_error() {
            return None;
        }
        let wait = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .map_or(Duration::from_secs(2 * attempt), Duration::from_secs)
            .min(MAX_RETRY_WAIT);
        tokio::time::sleep(wait).await;
        request = retry?;
    }
    None
}

async fn get_json<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder) -> Option<T> {
    send(request).await?.json().await.ok()
}

// --- MusicBrainz ---

/// One track of a release, as MusicBrainz lists it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ListedTrack {
    pub disc: i64,
    pub number: i64,
    pub title: String,
    pub length_ms: Option<i64>,
}

/// A release's track list: its title and tracks in order.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TrackList {
    pub release: String,
    pub tracks: Vec<ListedTrack>,
}

#[derive(Deserialize)]
struct MbReleases {
    #[serde(default)]
    releases: Vec<MbRelease>,
}

#[derive(Deserialize)]
struct MbRelease {
    title: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    media: Vec<MbMedium>,
}

#[derive(Deserialize)]
struct MbMedium {
    #[serde(default)]
    position: i64,
    #[serde(default)]
    tracks: Vec<MbTrack>,
}

#[derive(Deserialize)]
struct MbTrack {
    #[serde(default)]
    position: i64,
    title: String,
    #[serde(default)]
    length: Option<i64>,
}

/// The track list of the release of `release_group` (an album's MusicBrainz
/// id) that best fits an album of `songs` songs: the same number of tracks
/// if one has it, official releases first. None when MusicBrainz has none;
/// an error when it couldn't be asked.
pub async fn album_tracklist(
    contact: &str,
    release_group: &str,
    songs: usize,
) -> Result<Option<TrackList>, LibraryError> {
    let mut services = Services::new(Some(contact))?;
    let releases: MbReleases = services
        .musicbrainz_get(
            "release",
            &[
                ("release-group", release_group),
                ("inc", "recordings+media"),
                ("limit", "50"),
            ],
        )
        .await
        .ok_or_else(|| LibraryError::Task("MusicBrainz didn't answer".into()))?;
    let best = releases.releases.into_iter().min_by_key(|r| {
        let count: usize = r.media.iter().map(|m| m.tracks.len()).sum();
        let official = r.status.as_deref() == Some("Official");
        (count.abs_diff(songs), !official)
    });
    Ok(best.map(|release| TrackList {
        release: release.title,
        tracks: release
            .media
            .iter()
            .flat_map(|m| {
                m.tracks.iter().map(|t| ListedTrack {
                    disc: m.position.max(1),
                    number: t.position,
                    title: t.title.clone(),
                    length_ms: t.length,
                })
            })
            .collect(),
    }))
}

/// How far a song's length may be from a track's for a near title to count.
const NEAR_TITLE_LENGTH_MS: i64 = 5_000;

/// Titles that are nearly the same: the same with the spaces taken out
/// ("All The Mad Men", "All The Madmen"), or one holding the other as whole
/// words ("Intro/Up The Hill Backwards", "Up The Hill Backwards").
fn near_title(a: &str, b: &str) -> bool {
    let joined = |s: &str| s.replace(' ', "");
    if joined(a) == joined(b) {
        return true;
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    // A word or two ("Intro", "Time") is too little to go on.
    if short.split(' ').count() < 3 {
        return false;
    }
    format!(" {long} ").contains(&format!(" {short} "))
}

/// Matches songs (id, title, length) to a track list by title (as
/// playlists match them: case, punctuation and version notes aside), the
/// closest length deciding between tracks of one title. Songs left over
/// then take a track whose title is nearly theirs (`near_title`) when the
/// lengths agree within `NEAR_TITLE_LENGTH_MS`. Each track goes to one
/// song. Returns (song id, disc, track number).
pub fn match_tracks(
    list: &TrackList,
    songs: &[(i64, String, Option<i64>)],
) -> Vec<(i64, i64, i64)> {
    let cores: Vec<String> = list
        .tracks
        .iter()
        .map(|t| crate::playlist_match::core_title(&t.title))
        .collect();
    let gap = |track: &ListedTrack, length: &Option<i64>| match (track.length_ms, length) {
        (Some(a), Some(b)) => Some((a - b).abs()),
        _ => None,
    };
    let mut used = vec![false; list.tracks.len()];
    let mut out = Vec::new();
    let mut left = Vec::new();
    for (id, title, length) in songs {
        let core = crate::playlist_match::core_title(title);
        if core.is_empty() {
            continue;
        }
        let best = list
            .tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| !used[*i] && cores[*i] == core)
            .min_by_key(|(_, t)| gap(t, length).unwrap_or(i64::MAX));
        if let Some((i, track)) = best {
            used[i] = true;
            out.push((*id, track.disc, track.number));
        } else {
            left.push((*id, core, *length));
        }
    }
    for (id, core, length) in left {
        let best = list
            .tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| !used[*i] && near_title(&cores[*i], &core))
            .filter_map(|(i, t)| gap(t, &length).map(|g| (i, t, g)))
            .filter(|(_, _, g)| *g <= NEAR_TITLE_LENGTH_MS)
            .min_by_key(|(_, _, g)| *g);
        if let Some((i, track, _)) = best {
            used[i] = true;
            out.push((id, track.disc, track.number));
        }
    }
    out
}

#[derive(Deserialize)]
struct MbArtistSearch {
    artists: Vec<MbArtistHit>,
}

#[derive(Deserialize)]
struct MbArtistHit {
    id: String,
    name: String,
    score: u32,
}

#[derive(Deserialize)]
struct MbCount {
    count: u64,
}

#[derive(Deserialize)]
struct MbArtistDetail {
    #[serde(default)]
    genres: Vec<MbGenre>,
    #[serde(default)]
    relations: Vec<MbRelation>,
}

#[derive(Deserialize)]
struct MbGroupDetail {
    #[serde(default)]
    genres: Vec<MbGenre>,
    /// "1997-02-03", "1997" or empty.
    #[serde(rename = "first-release-date", default)]
    first_release_date: Option<String>,
}

/// The year from a MusicBrainz date ("1997-02-03", "1997"), if it has one.
fn first_year(date: Option<&str>) -> Option<i64> {
    date.and_then(|d| d.get(..4))
        .and_then(|y| y.parse().ok())
        .filter(|y| *y > 0)
}

#[derive(Deserialize)]
struct MbGenre {
    name: String,
    count: i64,
}

#[derive(Deserialize)]
struct MbRelation {
    #[serde(rename = "type")]
    kind: String,
    url: Option<MbUrl>,
}

#[derive(Deserialize)]
struct MbUrl {
    resource: String,
}

#[derive(Deserialize)]
struct MbGroupSearch {
    #[serde(rename = "release-groups", default)]
    groups: Vec<MbGroupHit>,
}

#[derive(Deserialize)]
struct MbGroupHit {
    id: String,
    title: String,
    score: u32,
    #[serde(rename = "artist-credit", default)]
    credit: Vec<MbCredit>,
}

#[derive(Deserialize)]
struct MbCredit {
    name: String,
}

struct MbArtist {
    mbid: String,
    genres: Option<String>,
    /// Wikidata item id, like "Q27916259".
    wikidata: Option<String>,
}

struct MbAlbum {
    mbid: String,
    genres: Option<String>,
    /// The year the release group first came out.
    first_year: Option<i64>,
}

/// Search hits whose name matches exactly (ignoring case and punctuation),
/// best score first.
fn exact_artists<'a>(hits: &'a [MbArtistHit], name: &str) -> Vec<&'a MbArtistHit> {
    let wanted = simplify(name);
    let mut exact: Vec<_> = hits
        .iter()
        .filter(|hit| hit.score >= 85 && simplify(&hit.name) == wanted)
        .collect();
    exact.sort_by_key(|hit| std::cmp::Reverse(hit.score));
    exact
}

/// The release group with this exact title, credited to this artist.
fn pick_group<'a>(groups: &'a [MbGroupHit], title: &str, artist: &str) -> Option<&'a MbGroupHit> {
    let (title, artist) = (simplify(title), simplify(artist));
    groups.iter().find(|group| {
        group.score >= 90
            && simplify(&group.title) == title
            && group.credit.iter().any(|c| simplify(&c.name) == artist)
    })
}

/// The most voted genres, comma separated.
fn top_genres(genres: &[MbGenre]) -> Option<String> {
    let mut genres: Vec<&MbGenre> = genres.iter().collect();
    genres.sort_by_key(|g| std::cmp::Reverse(g.count));
    let names: Vec<&str> = genres
        .iter()
        .take(MAX_GENRES)
        .map(|g| g.name.as_str())
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// A quoted Lucene phrase for MusicBrainz search.
fn lucene_phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

// --- Wikidata and Commons ---

#[derive(Deserialize)]
struct WdResponse {
    entities: HashMap<String, WdEntity>,
}

#[derive(Deserialize)]
struct WdEntity {
    #[serde(default)]
    sitelinks: HashMap<String, WdSitelink>,
    #[serde(default)]
    claims: HashMap<String, Vec<WdClaim>>,
}

#[derive(Deserialize)]
struct WdSitelink {
    title: String,
}

#[derive(Deserialize)]
struct WdClaim {
    mainsnak: WdSnak,
}

#[derive(Deserialize)]
struct WdSnak {
    datavalue: Option<WdValue>,
}

#[derive(Deserialize)]
struct WdValue {
    value: serde_json::Value,
}

struct Wikidata {
    /// Title of the English Wikipedia page.
    enwiki: Option<String>,
    /// Commons file name of the main image.
    image: Option<String>,
    /// Name of the Commons category with more pictures.
    commons_category: Option<String>,
}

#[derive(Deserialize)]
struct CommonsQuery {
    /// Missing when nothing matched (an empty category).
    #[serde(default)]
    query: CommonsPages,
}

#[derive(Default, Deserialize)]
struct CommonsPages {
    pages: HashMap<String, CommonsPage>,
}

#[derive(Deserialize)]
struct CommonsPage {
    #[serde(default)]
    title: String,
    #[serde(default)]
    imageinfo: Vec<CommonsImage>,
}

#[derive(Deserialize)]
struct CommonsImage {
    thumburl: Option<String>,
    descriptionurl: Option<String>,
    #[serde(default)]
    mime: String,
    /// The original's size.
    #[serde(default)]
    width: u64,
    #[serde(default)]
    height: u64,
    #[serde(default)]
    extmetadata: HashMap<String, CommonsMeta>,
}

impl CommonsImage {
    /// "Author (License)" from its metadata.
    fn credit(&self) -> String {
        let meta = |key: &str| {
            self.extmetadata
                .get(key)
                .and_then(|m| m.value.as_str())
                .map(strip_html)
                .filter(|v| !v.is_empty())
        };
        match (meta("Artist"), meta("LicenseShortName")) {
            (Some(author), Some(license)) => format!("{author} ({license})"),
            (Some(author), None) => author,
            (None, Some(license)) => license,
            (None, None) => "Wikimedia Commons".to_owned(),
        }
    }
}

#[derive(Deserialize)]
struct CommonsMeta {
    value: serde_json::Value,
}

struct CommonsPhoto {
    bytes: Vec<u8>,
    /// "Author (License)".
    credit: String,
    /// The file's page on Commons.
    page: String,
}

/// Plain text from Commons' HTML metadata (author names are often links).
fn strip_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// --- Deezer ---

#[derive(Deserialize)]
struct DeezerSearch {
    data: Vec<DeezerArtist>,
}

#[derive(Deserialize)]
struct DeezerArtist {
    name: String,
    nb_fan: u64,
    picture_big: String,
}

/// Where to fetch a Deezer picture from, in order. Deezer's API names
/// `cdn-images.dzcdn.net`, which has refused every request at times (403)
/// while its other hosts serve the same files, so those are tried first.
pub(crate) fn deezer_picture_urls(url: &str) -> Vec<String> {
    const MAIN: &str = "https://cdn-images.dzcdn.net/";
    match url.strip_prefix(MAIN) {
        Some(rest) => vec![
            format!("https://e-cdns-images.dzcdn.net/{rest}"),
            format!("https://cdns-images.dzcdn.net/{rest}"),
            url.to_owned(),
        ],
        None => vec![url.to_owned()],
    }
}

fn pick_deezer<'a>(artists: &'a [DeezerArtist], name: &str) -> Option<&'a str> {
    let wanted = simplify(name);
    artists
        .iter()
        // An empty image id ("/artist//") is Deezer's placeholder.
        .filter(|a| simplify(&a.name) == wanted && !a.picture_big.contains("/artist//"))
        .max_by_key(|a| a.nb_fan)
        .map(|a| a.picture_big.as_str())
}

// --- Wikipedia ---

#[derive(Deserialize)]
struct WikiSearch {
    pages: Vec<WikiPage>,
}

#[derive(Deserialize)]
struct WikiPage {
    key: String,
    title: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct WikiSummary {
    #[serde(rename = "type")]
    kind: String,
    extract: String,
    content_urls: WikiUrls,
}

#[derive(Deserialize)]
struct WikiUrls {
    desktop: WikiUrl,
}

#[derive(Deserialize)]
struct WikiUrl {
    page: String,
}

/// A page titled after the artist (optionally with a qualifier, like
/// "Punctual (duo)") whose description is about music.
fn pick_wikipedia<'a>(pages: &'a [WikiPage], name: &str) -> Option<&'a WikiPage> {
    let wanted = simplify(name);
    pages.iter().find(|page| {
        let base = page.title.split(" (").next().unwrap_or(&page.title);
        let about_music = page.description.as_deref().is_some_and(|d| {
            let d = d.to_lowercase();
            d.split(|c: char| !c.is_alphanumeric())
                .any(|word| MUSIC_WORDS.contains(&word))
        });
        simplify(base) == wanted && about_music
    })
}

/// Percent-encodes a Wikipedia page key for a URL path.
fn urlencode(key: &str) -> String {
    key.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'(' | b')' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deezer(name: &str, fans: u64, picture: &str) -> DeezerArtist {
        DeezerArtist {
            name: name.into(),
            nb_fan: fans,
            picture_big: picture.into(),
        }
    }

    fn page(title: &str, description: Option<&str>) -> WikiPage {
        WikiPage {
            key: title.replace(' ', "_"),
            title: title.into(),
            description: description.map(Into::into),
        }
    }

    #[test]
    fn deezer_picks_exact_name_with_most_fans() {
        let results = [
            deezer("Kream", 43, "https://x/artist/a/500x500.jpg"),
            deezer("KREAM", 9066, "https://x/artist/b/500x500.jpg"),
            deezer("Kream Band", 99999, "https://x/artist/c/500x500.jpg"),
            deezer("Kream", 100000, "https://x/artist//500x500-000000.jpg"),
        ];
        assert_eq!(
            pick_deezer(&results, "KREAM"),
            Some("https://x/artist/b/500x500.jpg")
        );
        assert_eq!(pick_deezer(&results, "Nobody"), None);
    }

    #[test]
    fn deezer_pictures_try_the_hosts_that_answer_first() {
        let urls = deezer_picture_urls("https://cdn-images.dzcdn.net/images/cover/ab/500x500.jpg");
        assert_eq!(
            urls,
            [
                "https://e-cdns-images.dzcdn.net/images/cover/ab/500x500.jpg",
                "https://cdns-images.dzcdn.net/images/cover/ab/500x500.jpg",
                "https://cdn-images.dzcdn.net/images/cover/ab/500x500.jpg",
            ]
        );
        assert_eq!(
            deezer_picture_urls("https://other/x.jpg"),
            ["https://other/x.jpg"]
        );
    }

    #[test]
    fn wikipedia_needs_matching_title_and_music() {
        let kream = [
            page("Kream", Some("Norwegian DJ duo")),
            page("Maxo Kream", Some("American rapper (born 1990)")),
        ];
        assert_eq!(
            pick_wikipedia(&kream, "KREAM").map(|p| p.title.as_str()),
            Some("Kream")
        );

        let punctual = [
            page(
                "Punctuality",
                Some("Doing something at or before a previously designated time"),
            ),
            page("Punctual (duo)", Some("British music production duo")),
        ];
        assert_eq!(
            pick_wikipedia(&punctual, "Punctual").map(|p| p.title.as_str()),
            Some("Punctual (duo)")
        );

        // A namesake who isn't a musician, or a musician with another name.
        let morten = [
            page("Morten", Some("Given name")),
            page("Morten Harket", Some("Norwegian singer (born 1959)")),
        ];
        assert!(pick_wikipedia(&morten, "MORTEN").is_none());
    }

    #[test]
    fn page_keys_are_encoded() {
        assert_eq!(urlencode("Punctual_(duo)"), "Punctual_(duo)");
        assert_eq!(urlencode("Björk"), "Bj%C3%B6rk");
        assert_eq!(urlencode("AC/DC"), "AC%2FDC");
    }

    fn hit(id: &str, name: &str, score: u32) -> MbArtistHit {
        MbArtistHit {
            id: id.into(),
            name: name.into(),
            score,
        }
    }

    #[test]
    fn musicbrainz_exact_name_candidates() {
        let hits = [
            hit("no", "KREAM", 100),
            hit("maxo", "Maxo Kream", 92),
            hit("kr", "KREAM", 90),
            hit("weak", "Kream", 60),
        ];
        let ids: Vec<&str> = exact_artists(&hits, "Kream")
            .iter()
            .map(|h| h.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["no", "kr"],
            "exact names only, best first, weak scores dropped"
        );
    }

    #[test]
    fn first_years_come_from_musicbrainz_dates() {
        let detail: MbGroupDetail =
            serde_json::from_str(r#"{"first-release-date":"1997-02-03","genres":[]}"#).unwrap();
        assert_eq!(first_year(detail.first_release_date.as_deref()), Some(1997));
        assert_eq!(first_year(Some("2013")), Some(2013));
        assert_eq!(first_year(Some("")), None);
        let none: MbGroupDetail = serde_json::from_str(r#"{"genres":[]}"#).unwrap();
        assert_eq!(first_year(none.first_release_date.as_deref()), None);
    }

    #[test]
    fn tracks_match_by_title_and_length() {
        let list = TrackList {
            release: "Album".into(),
            tracks: vec![
                ListedTrack {
                    disc: 1,
                    number: 1,
                    title: "Intro".into(),
                    length_ms: Some(60_000),
                },
                ListedTrack {
                    disc: 1,
                    number: 2,
                    title: "Song (Remastered)".into(),
                    length_ms: Some(200_000),
                },
                ListedTrack {
                    disc: 2,
                    number: 1,
                    title: "Intro".into(),
                    length_ms: Some(90_000),
                },
            ],
        };
        let songs = vec![
            (10, "song".to_owned(), Some(201_000)),
            (11, "Intro".to_owned(), Some(89_000)),
            (12, "Intro".to_owned(), Some(61_000)),
            (13, "Bonus".to_owned(), None),
        ];
        assert_eq!(
            match_tracks(&list, &songs),
            [(10, 1, 2), (11, 2, 1), (12, 1, 1)]
        );
    }

    #[test]
    fn near_titles_match_when_the_lengths_agree() {
        let track = |number, title: &str, length_ms| ListedTrack {
            disc: 1,
            number,
            title: title.into(),
            length_ms: Some(length_ms),
        };
        let list = TrackList {
            release: "Album".into(),
            tracks: vec![
                track(1, "Up The Hill Backwards (2018 Remaster)", 231_000),
                track(2, "All The Madmen (2018 Remaster)", 399_000),
                track(3, "Time", 311_000),
                track(4, "Never Let Me Down", 236_000),
            ],
        };
        let songs = vec![
            (10, "Intro/Up The Hill Backwards".to_owned(), Some(232_000)),
            (11, "All The Mad Men".to_owned(), Some(398_000)),
            // Near the title but far from the length.
            (12, "Never Let Me Down Again".to_owned(), Some(290_000)),
            // A short title is too little to go on.
            (13, "Time Again".to_owned(), Some(311_000)),
        ];
        assert_eq!(match_tracks(&list, &songs), [(10, 1, 1), (11, 1, 2)]);
    }

    #[test]
    fn release_group_needs_title_and_artist() {
        let group = |id: &str, title: &str, artist: &str, score| MbGroupHit {
            id: id.into(),
            title: title.into(),
            score,
            credit: vec![MbCredit {
                name: artist.into(),
            }],
        };
        let groups = [
            group(
                "collab",
                "Random Access Memories: The Collaborators",
                "Daft Punk",
                88,
            ),
            group("other", "Random Access Memories", "Tribute Band", 95),
            group("ram", "Random Access Memories", "Daft Punk", 100),
        ];
        let picked = pick_group(&groups, "Random Access Memories", "Daft Punk");
        assert_eq!(picked.map(|g| g.id.as_str()), Some("ram"));
    }

    #[test]
    fn genres_and_text_helpers() {
        let genres = [
            MbGenre {
                name: "house".into(),
                count: 1,
            },
            MbGenre {
                name: "edm".into(),
                count: 3,
            },
        ];
        assert_eq!(top_genres(&genres).as_deref(), Some("edm, house"));
        assert_eq!(top_genres(&[]), None);
        assert_eq!(lucene_phrase(r#"Say "Hi" \o/"#), r#""Say \"Hi\" \\o/""#);
        assert_eq!(
            strip_html(r#"<a href="//commons.wikimedia.org/wiki/User:X">Mitchell  Bethea</a>"#),
            "Mitchell Bethea"
        );
    }

    /// Talks to Wikimedia Commons; run by hand with `--ignored`.
    #[tokio::test]
    #[ignore = "needs the internet"]
    async fn commons_photo_has_credit() {
        let services = Services::new(None).unwrap();
        let photo = services
            .commons_photo("DSC00802 KREAM at Electric Zoo 2.jpg")
            .await
            .found()
            .expect("photo");
        assert_eq!(art::mime_type(&photo.bytes), "image/jpeg");
        assert_eq!(photo.credit, "Mitchell Bethea (CC BY-SA 4.0)");
        assert!(photo
            .page
            .starts_with("https://commons.wikimedia.org/wiki/File:"));
    }
}
