//! The auto mix: what plays when nobody has requested anything. The
//! active playlist (shuffled through the bag or in order), wild play
//! (the whole library) and radio, the last two weighted by what parties
//! did with each song.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use djinn_engine::Command;
use djinn_store::PlaySource;

use super::bag::ShuffleBag;
use super::mix::{self, Copies, Learned, Mixer, Radio, RadioSeed, SongLinks};
use super::{
    Jukebox, Pending, RunningMode, ACTIVE_PLAYLIST, AVOID_COPIES, DEFAULT_HISTORY_WINDOW,
    HISTORY_WINDOW, NEVER_PLAYED, PLAYLIST_CURSOR, RADIO, RECENTLY_ADDED, RECENT_SONGS, WILD_PLAY,
};
use crate::events::{PlaylistRef, ServerEvent};
use crate::settings;

/// Setting: the radio playing, as JSON ([`Radio`]).
const RADIO_SETTING: &str = "radio";
/// Radio draws from this many songs at a time.
const RADIO_POOL: usize = 150;
/// Only this much of the radio's history steers it.
const RADIO_MEMORY_MS: i64 = 2 * 60 * 60 * 1000;
/// How long party weights are reused before being read again.
const PARTY_REFRESH: Duration = Duration::from_secs(120);
/// Setting: 1 to weigh wild play and radio by what parties did.
pub const SMART_PLAY: &str = "smart_play";
/// Setting: 1 to also order shuffled playlists by it.
pub const SMART_PLAYLISTS: &str = "smart_playlists";
/// Setting: how much it counts, 0 to 100 (percent).
pub const SMART_STRENGTH: &str = "smart_strength";

impl Jukebox {
    /// Call after the active playlist's contents (or the library) change.
    pub async fn auto_mix_changed(&mut self) -> anyhow::Result<()> {
        self.load_active().await?;
        self.refresh_next().await?;
        self.broadcast_now_playing();
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    /// Makes `id` the active playlist and starts it now, optionally from a
    /// given song. Requests still play first, and a request that is playing
    /// is not cut off.
    pub async fn play_playlist(&mut self, id: i64, from_track: Option<i64>) -> anyhow::Result<()> {
        self.start_playlist(id, from_track, true).await
    }

    /// Starts the party mode's own mix. The song playing finishes first.
    pub async fn play_mode(&mut self) -> anyhow::Result<()> {
        self.start_playlist(WILD_PLAY, None, false).await
    }

    /// `cut` skips the auto mix song playing.
    async fn start_playlist(
        &mut self,
        id: i64,
        from_track: Option<i64>,
        cut: bool,
    ) -> anyhow::Result<()> {
        self.store
            .set_setting(
                &super::room_key(self.room, ACTIVE_PLAYLIST),
                &id.to_string(),
            )
            .await?;
        self.store
            .set_setting(&super::room_key(self.room, PLAYLIST_CURSOR), "0")
            .await?;
        self.planned.clear();
        self.bag = ShuffleBag::default();
        self.cursor = None;
        self.start_at = from_track;
        // A pool pick already lined up belongs to the old playlist.
        if let Some(old) = self.queued.take_if(|q| q.source == PlaySource::Pool) {
            self.replaced.push_back(old);
        }
        self.load_active().await?;
        self.refresh_next().await?;
        let request_playing = self
            .playing
            .as_ref()
            .is_some_and(|p| p.pending.source == PlaySource::Request);
        if cut && self.playing.is_some() && !request_playing {
            self.skip_requested_by = None;
            (self.engine)(Command::Skip);
        }
        (self.engine)(Command::Play);
        self.broadcast_now_playing();
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    pub fn set_mixer(&mut self, mixer: Arc<dyn Mixer>) {
        self.mixer = Some(mixer);
    }

    pub fn set_copies(&mut self, copies: Arc<dyn Copies>) {
        self.copies = Some(copies);
    }

    /// Shares the house's party mode with this room.
    pub fn set_running_mode(&mut self, mode: Arc<RunningMode>) {
        self.mode = mode;
    }

    /// The party mode, if one is on, lets this song play.
    pub(super) fn allowed(&self, id: i64) -> bool {
        self.mode.get().is_none_or(|mode| mode.allows(id))
    }

    /// Call after a party mode starts, changes or ends: requests it bans go,
    /// and what's planned is drawn again. The song playing finishes.
    pub async fn mode_changed(&mut self) -> anyhow::Result<()> {
        self.party_changed();
        let mut removed = 0;
        for item in self.store.queue(self.room).await? {
            let on_its_way = self.in_flight.iter().any(|p| p.request_id == Some(item.id));
            if !on_its_way && !self.allowed(item.track.id) {
                self.store.remove_request(item.id).await?;
                removed += 1;
            }
        }
        // Reads the auto mix's name again and forgets its plan.
        self.load_active().await?;
        if removed > 0 {
            tracing::info!(
                room = self.room,
                removed,
                "requests the party mode bans removed"
            );
        }
        self.queue_changed().await?;
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    /// Starts a radio from `seed` (named `name`), like a playlist: a song
    /// seed plays first, then songs like it.
    pub async fn start_radio(&mut self, seed: RadioSeed, name: String) -> anyhow::Result<()> {
        let first = match &seed {
            RadioSeed::Track { id } => Some(*id),
            _ => None,
        };
        let radio = Radio {
            seed,
            name,
            started_at: djinn_store::now_ms(),
        };
        self.store
            .set_setting(
                &super::room_key(self.room, RADIO_SETTING),
                &serde_json::to_string(&radio)?,
            )
            .await?;
        self.play_playlist(RADIO, first).await
    }

    /// No playlist plays when the requests run out.
    pub async fn stop_auto_mix(&mut self) -> anyhow::Result<()> {
        self.store
            .set_setting(&super::room_key(self.room, ACTIVE_PLAYLIST), "0")
            .await?;
        self.auto_mix_changed().await
    }

    pub(super) async fn load_active(&mut self) -> anyhow::Result<()> {
        self.clear_plan();
        let id =
            settings::number(&self.store, &super::room_key(self.room, ACTIVE_PLAYLIST), 0).await?;
        self.radio = None;
        self.active = match id {
            0 => None,
            RADIO => {
                let radio: Option<Radio> = self
                    .store
                    .get_setting(&super::room_key(self.room, RADIO_SETTING))
                    .await?
                    .and_then(|json| serde_json::from_str(&json).ok());
                self.radio = radio;
                self.radio.as_ref().map(|r| PlaylistRef {
                    id: RADIO,
                    name: format!("Radio: {}", r.name),
                    shuffle: true,
                })
            }
            WILD_PLAY => Some(PlaylistRef {
                id: WILD_PLAY,
                name: self
                    .mode
                    .get()
                    .map_or_else(|| "Wild play".to_owned(), |mode| mode.name.clone()),
                shuffle: true,
            }),
            RECENTLY_ADDED => Some(PlaylistRef {
                id: RECENTLY_ADDED,
                name: "Recently added".to_owned(),
                shuffle: false,
            }),
            NEVER_PLAYED => Some(PlaylistRef {
                id: NEVER_PLAYED,
                name: "Never played".to_owned(),
                shuffle: true,
            }),
            id => self.store.playlist_summary(id).await?.map(|p| PlaylistRef {
                id: p.id,
                name: p.name,
                shuffle: p.shuffle,
            }),
        };
        Ok(())
    }

    /// Songs the active playlist covers, in order, with weights (1 for a
    /// playlist's songs; radio's from the mixer). Songs the party mode bans
    /// are left out, and wild play leans where the mode does.
    pub(super) async fn auto_mix(&self) -> anyhow::Result<Vec<(i64, f32)>> {
        let even = |ids: Vec<i64>| ids.into_iter().map(|id| (id, 1.0)).collect();
        let Some(playlist) = &self.active else {
            return Ok(Vec::new());
        };
        let mut pool: Vec<(i64, f32)> = match playlist.id {
            WILD_PLAY => even(self.store.library_track_ids().await?),
            RADIO => self.radio_pool().await?,
            id => even(self.list_ids(id).await?),
        };
        if let Some(mode) = self.mode.get() {
            if playlist.id == WILD_PLAY {
                pool = mode.mix(pool);
            } else {
                pool.retain(|(id, _)| mode.allows(*id));
            }
        }
        Ok(pool)
    }

    /// A playlist's or built-in list's playable songs, in order.
    async fn list_ids(&self, id: i64) -> anyhow::Result<Vec<i64>> {
        Ok(match id {
            RECENTLY_ADDED => self.store.recently_added_ids(RECENT_SONGS).await?,
            NEVER_PLAYED => self.store.never_played_ids().await?,
            id => self.store.playlist_track_ids(id).await?,
        })
    }

    async fn radio_pool(&self) -> anyhow::Result<Vec<(i64, f32)>> {
        let (Some(radio), Some(mixer)) = (&self.radio, &self.mixer) else {
            return Ok(Vec::new());
        };
        let since = radio
            .started_at
            .max(djinn_store::now_ms() - RADIO_MEMORY_MS);
        let plays = self.store.plays_since(since).await?;
        // Played through pulls the mix along; "play less" pushes it away; a
        // plain skip does neither (it may only mean not now).
        let played: Vec<i64> = plays.iter().filter(|p| !p.1).map(|p| p.0).collect();
        let skipped: Vec<i64> = plays.iter().filter(|p| p.2).map(|p| p.0).collect();
        let mut pool = mixer.radio(&radio.seed, &played, &skipped);
        pool.truncate(RADIO_POOL);
        tracing::debug!(
            radio = %radio.name,
            played = played.len(),
            skipped = skipped.len(),
            top = ?&pool[..pool.len().min(8)],
            "radio pool"
        );
        Ok(pool)
    }

    /// True if the active playlist draws by weight (wild play and radio).
    pub(super) fn weighted(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|p| p.id == WILD_PLAY || p.id == RADIO)
    }

    /// Each song's weight after what parties of the style in use did with
    /// it (and with its artists and genres), read again every couple of
    /// minutes. Empty with smart play off.
    pub(super) async fn party_weights(&mut self) -> anyhow::Result<HashMap<i64, f32>> {
        if let Some((at, weights)) = &self.party {
            if at.elapsed() < PARTY_REFRESH {
                return Ok(weights.clone());
            }
        }
        let style = self.store.active_party_style().await?;
        let weights = match style {
            Some(style) if settings::flag(&self.store, SMART_PLAY, true).await? => {
                let strength = settings::number(&self.store, SMART_STRENGTH, 100)
                    .await?
                    .clamp(0, 100) as f32
                    / 100.0;
                let history = self.store.party_history(style).await?;
                let links = self.links();
                Learned::new(&history, &links).weights(&links, strength)
            }
            _ => HashMap::new(),
        };
        self.party = Some((Instant::now(), weights.clone()));
        Ok(weights)
    }

    /// Each song's artists and genres, from the mixer (none without one).
    pub fn links(&self) -> Arc<SongLinks> {
        self.mixer
            .as_ref()
            .map_or_else(Arc::default, |mixer| mixer.links())
    }

    /// Call after the style in use or the smart play settings change.
    pub fn party_changed(&mut self) {
        self.party = None;
    }

    /// The active playlist's next song: shuffled through the bag, or the
    /// one after the last it played.
    pub(super) async fn draw(&mut self, pool: &[(i64, f32)]) -> anyhow::Result<Option<Pending>> {
        self.draw_after(pool, &[]).await
    }

    /// The song after `ahead` (songs already lined up, oldest first): they
    /// count as played, and an in-order playlist carries on from the last.
    async fn draw_after(
        &mut self,
        pool: &[(i64, f32)],
        ahead: &[i64],
    ) -> anyhow::Result<Option<Pending>> {
        let ids: Vec<i64> = pool.iter().map(|(id, _)| *id).collect();
        // A radio's first song needn't be in its pool.
        let radio = self.active.as_ref().is_some_and(|p| p.id == RADIO);
        let start = if ahead.is_empty() {
            self.start_at.take()
        } else {
            None
        };
        let id = match start.filter(|id| (radio && self.allowed(*id)) || ids.contains(id)) {
            Some(id) => Some(id),
            None if self.weighted() => self.weighted_draw(pool, ahead).await?,
            None if self.active.as_ref().is_some_and(|p| !p.shuffle) => {
                let anchor = match ahead.last() {
                    Some(&last) => Some(last),
                    None => self.playable_anchor(&ids).await?,
                };
                next_in_order(&ids, anchor)
            }
            None => self.shuffle_draw(&ids, ahead).await?,
        };
        let Some(id) = id else { return Ok(None) };
        Ok(self.store.track(id).await?.map(|track| Pending {
            track,
            source: PlaySource::Pool,
            request_id: None,
            requested_by: None,
            backers: Vec::new(),
            resume: None,
        }))
    }

    /// The latest playlist song on its way or playing, else the last one played.
    fn order_anchor(&self) -> Option<i64> {
        self.in_flight
            .iter()
            .rev()
            .find(|p| p.source == PlaySource::Pool)
            .or(self
                .playing
                .as_ref()
                .map(|p| &p.pending)
                .filter(|p| p.source == PlaySource::Pool))
            .map(|p| p.track.id)
            .or(self.cursor)
    }

    /// The anchor, or if it can no longer play, the nearest song before it
    /// that can, so the playlist carries on from there and doesn't restart.
    async fn playable_anchor(&self, playable: &[i64]) -> anyhow::Result<Option<i64>> {
        let anchor = self.order_anchor();
        let (Some(anchor_id), Some(playlist)) = (anchor, &self.active) else {
            return Ok(anchor);
        };
        if playable.contains(&anchor_id) {
            return Ok(anchor);
        }
        let order = match playlist.id {
            RECENTLY_ADDED => self.list_ids(RECENTLY_ADDED).await?,
            id => self.store.playlist_order_ids(id).await?,
        };
        Ok(previous_playable(&order, playable, anchor_id))
    }

    /// The planned song to play next, if it still belongs to the auto mix.
    /// Ones that don't any more are dropped.
    pub(super) fn take_planned(&mut self, pool: &[(i64, f32)]) -> Option<Pending> {
        let radio = self.active.as_ref().is_some_and(|p| p.id == RADIO);
        while let Some(next) = self.planned.pop_front() {
            let id = next.track.id;
            if (radio && self.allowed(id)) || pool.iter().any(|p| p.0 == id) {
                return Some(next);
            }
            self.bag.put_back(next.track.id);
        }
        None
    }

    /// Forgets the plan; its songs go back in the shuffle bag.
    pub(super) fn clear_plan(&mut self) {
        while let Some(old) = self.planned.pop_front() {
            self.bag.put_back(old.track.id);
        }
    }

    /// Plans the auto mix's next few songs after the one lined up.
    pub(super) async fn top_up_plan(&mut self) -> anyhow::Result<()> {
        if self.active.is_none() || self.start_at.is_some() {
            return Ok(());
        }
        let want = self.plan_len();
        if self.planned.len() >= want {
            return Ok(());
        }
        let pool = self.auto_mix().await?;
        if pool.is_empty() {
            return Ok(());
        }
        let mut ahead: Vec<i64> = self
            .queued
            .iter()
            .filter(|q| q.source == PlaySource::Pool)
            .chain(self.planned.iter())
            .map(|p| p.track.id)
            .collect();
        while self.planned.len() < want {
            let Some(next) = self.draw_after(&pool, &ahead).await? else {
                break;
            };
            // A playlist shorter than the plan comes round again: stop there.
            if ahead.contains(&next.track.id) {
                self.bag.put_back(next.track.id);
                break;
            }
            ahead.push(next.track.id);
            self.planned.push_back(next);
        }
        Ok(())
    }

    async fn shuffle_draw(&mut self, pool: &[i64], ahead: &[i64]) -> anyhow::Result<Option<i64>> {
        let (recent, window) = self.recent(ahead).await?;
        let weights = if settings::flag(&self.store, SMART_PLAYLISTS, false).await? {
            self.party_weights().await?
        } else {
            HashMap::new()
        };
        self.bag.set_weights(weights);
        // The mood dial picks among the next few songs of the cycle.
        let lean = self.mood_lean().await?;
        let weigh = lean.map(|(mood, strength, links)| {
            move |id: i64| mix::mood_weight(links.energy.get(&id).copied(), mood, strength)
        });
        let weigh = weigh.as_ref().map(|f| f as &dyn Fn(i64) -> f32);
        Ok(self
            .bag
            .draw_leaning(pool, &recent, window, weigh, &mut self.rng))
    }

    /// Wild play and radio: by weight, after the party's history, never a
    /// song that played recently.
    async fn weighted_draw(
        &mut self,
        pool: &[(i64, f32)],
        ahead: &[i64],
    ) -> anyhow::Result<Option<i64>> {
        let (recent, window) = self.recent(ahead).await?;
        let recent: HashSet<i64> = recent.into_iter().take(window).collect();
        let mut weights = self.party_weights().await?;
        if let Some((mood, strength, links)) = self.mood_lean().await? {
            for &(id, _) in pool {
                let fit = mix::mood_weight(links.energy.get(&id).copied(), mood, strength);
                *weights.entry(id).or_insert(1.0) *= fit;
            }
        }
        // Artists spread out: none twice within a few songs, and one heard
        // a lot lately comes up less (an artist radio's own artist only
        // keeps the gap).
        let links = self.links();
        let artist_of = |id: i64| links.artists.get(&id).and_then(|a| a.first().copied());
        let (latest, _) = self.latest(ahead).await?;
        let favored = match self.radio.as_ref().map(|r| &r.seed) {
            Some(RadioSeed::Artist { id })
                if self.active.as_ref().is_some_and(|p| p.id == RADIO) =>
            {
                mix::Favored::new([*id], mix::FAVORED_GAP)
            }
            _ => mix::Favored::default(),
        };
        let spread = mix::ArtistSpread::new(latest.iter().map(|&id| artist_of(id)), favored);
        let spread_pool: Vec<(i64, f32)> = pool
            .iter()
            .map(|&(id, w)| (id, w * spread.factor(artist_of(id))))
            .collect();
        let pool = if spread_pool
            .iter()
            .any(|(id, w)| *w > 0.0 && !recent.contains(id))
        {
            spread_pool
        } else {
            pool.to_vec()
        };
        Ok(mix::weighted_draw(&pool, &recent, &weights, &mut self.rng))
    }

    /// Songs played recently, newest first, and how many of them count:
    /// those lined up (`ahead`) and on their way, on top of the configured
    /// window of history.
    async fn recent(&self, ahead: &[i64]) -> anyhow::Result<(Vec<i64>, usize)> {
        let (recent, counted) = self.latest(ahead).await?;
        match &self.copies {
            Some(copies) if settings::flag(&self.store, AVOID_COPIES, true).await? => {
                Ok(with_copies(&recent, counted, copies.as_ref()))
            }
            _ => Ok((recent, counted)),
        }
    }

    /// The songs lined up and played lately, newest first (without their
    /// copies), and how many of them count.
    async fn latest(&self, ahead: &[i64]) -> anyhow::Result<(Vec<i64>, usize)> {
        let window = super::room_number(
            &self.store,
            self.room,
            HISTORY_WINDOW,
            DEFAULT_HISTORY_WINDOW,
        )
        .await?
        .max(0);
        // Newest first: what's lined up (latest first), then on its way,
        // then playing.
        let mut recent: Vec<i64> = ahead
            .iter()
            .rev()
            .copied()
            .chain(self.in_flight.iter().rev().map(|p| p.track.id))
            .chain(self.playing.iter().map(|p| p.pending.track.id))
            .collect();
        let upcoming = recent.len();
        recent.extend(self.store.recent_track_ids(self.room, window).await?);
        let counted = usize::try_from(window).unwrap_or(0) + upcoming;
        Ok((recent, counted))
    }
}

/// `recent` with each counted song's copies right after it, so they count
/// as played too, and how many now count.
pub(super) fn with_copies(
    recent: &[i64],
    counted: usize,
    copies: &dyn Copies,
) -> (Vec<i64>, usize) {
    let counted = counted.min(recent.len());
    let mut out = Vec::with_capacity(recent.len());
    for &id in &recent[..counted] {
        out.push(id);
        out.extend(copies.copies_of(id));
    }
    let now_counted = out.len();
    out.extend_from_slice(&recent[counted..]);
    (out, now_counted)
}

/// The closest song before `anchor` in `order` that's in `playable`.
pub(super) fn previous_playable(order: &[i64], playable: &[i64], anchor: i64) -> Option<i64> {
    let at = order.iter().position(|&id| id == anchor)?;
    order[..at]
        .iter()
        .rev()
        .find(|id| playable.contains(id))
        .copied()
}

/// The song after `anchor` in `ids`, wrapping around; the first song if
/// there's no anchor (or it left the playlist).
pub(super) fn next_in_order(ids: &[i64], anchor: Option<i64>) -> Option<i64> {
    let first = *ids.first()?;
    match anchor.and_then(|a| ids.iter().position(|&id| id == a)) {
        Some(i) => ids.get(i + 1).copied().or(Some(first)),
        None => Some(first),
    }
}
