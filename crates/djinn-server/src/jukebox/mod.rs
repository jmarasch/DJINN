//! Decides what plays: requests first, then the active playlist. Feeds the engine
//! and turns its events into history and live updates.
//!
//! Tracks move through three stages: `queued` (sent to the engine as the
//! next track), `in_flight` (the engine is decoding it, but it isn't audible
//! yet), and `playing`. A request stays in the request queue until it
//! becomes audible, so "up next" is always visible. The song playing, and
//! how far it got, is saved as it goes, so after a restart it carries on
//! where it was.

mod auto;
mod bag;
mod gain;
mod linked;
pub(crate) mod mix;
mod mode;
mod mood;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;

use djinn_engine::{
    Command, EndReason, EqualizerConfig, Event as EngineEvent, PlayState as EngineState, TrackId,
    BAND_HZ, MAX_BAND_DB, MAX_OUTPUT_GAIN_DB, MIN_OUTPUT_GAIN_DB,
};
use djinn_store::{
    AddRequestError, Backer, PlaySource, QueueItem, RequestLimits, RequestOrigin, RequestOutcome,
    Store, Track, User, Withdrawal,
};
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

pub use self::auto::{SMART_PLAY, SMART_PLAYLISTS, SMART_STRENGTH};
use self::bag::ShuffleBag;
pub use self::gain::{
    ReplayGain, ReplayGainMode, MAX_PREAMP_DB, REPLAY_GAIN_MODE, REPLAY_GAIN_PREAMP,
};
pub use self::linked::{LinkedFile, LinkedFiles};
pub use self::mix::{Copies, Learned, Mixer, Radio, RadioSeed, SongLinks};
pub use self::mode::{ModeSongs, RunningMode};
pub use self::mood::{MoodError, MoodState, DEFAULT_MOOD_STRENGTH, MOOD_DIAL, MOOD_STRENGTH};
use crate::events::{
    Entry, NowPlaying, OutputStatus, PlayState, PlayerState, PlaylistRef, ServerEvent,
};
use crate::settings;

pub const HISTORY_WINDOW: &str = "history_window";
/// Whether a copy of a song that played recently counts as played (on
/// unless turned off).
pub const AVOID_COPIES: &str = "avoid_copies";
pub const PER_USER_LIMIT: &str = "per_user_limit";
pub const VOLUME: &str = "volume";
/// Most requests the whole queue may hold; 0 means no cap.
pub const MAX_QUEUE: &str = "max_queue";
/// Crossfade between songs, in seconds (0 joins them gaplessly).
pub const CROSSFADE: &str = "crossfade_secs";
pub const EQUALIZER_SETTING: &str = "equalizer";
/// Playlist that plays when nobody has requested anything; 0 or missing
/// means none.
pub const ACTIVE_PLAYLIST: &str = "active_playlist";
/// The active "playlist" id for wild play: random songs from the whole
/// library.
pub const WILD_PLAY: i64 = -1;
/// The active "playlist" id for radio (see the `radio` setting).
pub const RADIO: i64 = -2;
/// The active "playlist" ids for the built-in lists: this library's newest
/// songs, and songs nobody has played.
pub const RECENTLY_ADDED: i64 = -3;
pub const NEVER_PLAYED: i64 = -4;
/// How many songs Recently added holds.
pub const RECENT_SONGS: i64 = 200;
/// Votes that skip a song; 0 turns skip voting off.
pub const SKIP_VOTES: &str = "skip_votes";
/// Last song the active playlist played, so in-order playback resumes.
const PLAYLIST_CURSOR: &str = "playlist_cursor";
/// The song playing and how far it got (a [`Resume`]), for carrying on
/// after a restart.
const RESUME: &str = "resume";
/// How often the position playing is saved, in seconds.
const RESUME_EVERY_SECS: u64 = 5;
pub const DEFAULT_HISTORY_WINDOW: i64 = 25;
pub const DEFAULT_PER_USER_LIMIT: i64 = 3;
const DEFAULT_VOLUME: i64 = 80;
/// Tracks replaced in the engine's slot that it may already have taken.
const MAX_REPLACED: usize = 8;
/// The engine's id for the speaker sync tone; never a song's.
pub const TONE_ID: i64 = -7;
/// Auto mix songs planned beyond the next one, so screens can show what's
/// coming and it plays in that order.
const PLAN_AHEAD: usize = 4;
/// The most auto mix songs planned when nodes ask to keep more ready.
const MAX_PLAN: usize = 50;
/// How long a node's ask for a longer plan holds without being repeated
/// (nodes check in every 5 s).
const PLAN_WISH_SECS: u64 = 30;

pub type EngineSink = Box<dyn Fn(Command) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerSettings {
    pub enabled: bool,
    pub bands_db: [f32; BAND_HZ.len()],
    pub output_gain_db: f32,
    /// Lower the output by the biggest band boost so the EQ never adds level
    /// (and so a preset can't drive a loud song into the limiter). Defaults on,
    /// including for settings saved before this field existed.
    pub auto_headroom: bool,
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            bands_db: [0.0; BAND_HZ.len()],
            output_gain_db: 0.0,
            auto_headroom: true,
        }
    }
}

impl EqualizerSettings {
    pub fn valid(self) -> bool {
        self.bands_db
            .iter()
            .all(|gain| gain.is_finite() && gain.abs() <= MAX_BAND_DB)
            && self.output_gain_db.is_finite()
            && (MIN_OUTPUT_GAIN_DB..=MAX_OUTPUT_GAIN_DB).contains(&self.output_gain_db)
    }

    pub fn engine_config(self) -> EqualizerConfig {
        EqualizerConfig {
            enabled: self.enabled,
            bands_db: self.bands_db,
            output_gain_db: self.output_gain_db,
            auto_headroom: self.auto_headroom,
        }
    }
}

#[derive(Deserialize)]
struct LegacyEqualizerSettings {
    enabled: bool,
    bands_db: [f32; 5],
}

fn parse_equalizer(saved: Option<&str>) -> EqualizerSettings {
    let Some(saved) = saved else {
        return EqualizerSettings::default();
    };
    if let Ok(settings) = serde_json::from_str::<EqualizerSettings>(saved) {
        return if settings.valid() {
            settings
        } else {
            EqualizerSettings::default()
        };
    }
    let Ok(old) = serde_json::from_str::<LegacyEqualizerSettings>(saved) else {
        return EqualizerSettings::default();
    };
    if old
        .bands_db
        .iter()
        .any(|gain| !gain.is_finite() || gain.abs() > MAX_BAND_DB)
    {
        return EqualizerSettings::default();
    }
    const OLD_HZ: [u32; 5] = [60, 250, 1000, 4000, 12000];
    let bands_db = std::array::from_fn(|index| {
        let frequency = BAND_HZ[index];
        if frequency <= OLD_HZ[0] {
            return old.bands_db[0];
        }
        if frequency >= OLD_HZ[4] {
            return old.bands_db[4];
        }
        let upper = OLD_HZ.partition_point(|&old_hz| old_hz < frequency);
        let lower = upper - 1;
        let fraction = (f64::from(frequency) / f64::from(OLD_HZ[lower])).ln()
            / (f64::from(OLD_HZ[upper]) / f64::from(OLD_HZ[lower])).ln();
        old.bands_db[lower] + (old.bands_db[upper] - old.bands_db[lower]) * fraction as f32
    });
    EqualizerSettings {
        enabled: old.enabled,
        bands_db,
        output_gain_db: 0.0,
        auto_headroom: true,
    }
}

#[derive(Clone, Debug)]
struct Pending {
    track: Track,
    source: PlaySource,
    request_id: Option<i64>,
    requested_by: Option<(i64, String)>,
    /// Others who asked for it too.
    backers: Vec<Backer>,
    /// Carrying on with a song cut off by a restart: its play and where it
    /// got to, in milliseconds.
    resume: Option<(i64, u64)>,
}

/// What [`RESUME`] holds.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Resume {
    track_id: i64,
    source: PlaySource,
    requested_by: Option<(i64, String)>,
    #[serde(default)]
    backers: Vec<Backer>,
    play_event: i64,
    position_ms: u64,
    paused: bool,
}

impl Pending {
    fn entry(&self) -> Entry {
        Entry {
            track: self.track.clone(),
            source: self.source,
            requested_by: self.requested_by.as_ref().map(|(_, name)| name.clone()),
            requested_by_id: self.requested_by.as_ref().map(|(id, _)| *id),
            backers: self.backers.iter().map(|b| b.name.clone()).collect(),
        }
    }
}

struct Playing {
    pending: Pending,
    play_event: i64,
    position_ms: u64,
    /// Where it started, when it carried on after a restart; the engine
    /// counts from there.
    offset_ms: u64,
}

pub struct Jukebox {
    /// The room this jukebox plays for.
    room: i64,
    store: Store,
    engine: EngineSink,
    events: broadcast::Sender<ServerEvent>,
    bag: ShuffleBag,
    rng: StdRng,
    queued: Option<Pending>,
    replaced: VecDeque<Pending>,
    in_flight: VecDeque<Pending>,
    /// Auto mix songs to play after `queued`, drawn ahead (see PLAN_AHEAD).
    planned: VecDeque<Pending>,
    playing: Option<Playing>,
    /// Songs fading out under the playing one during a crossfade.
    ending: Vec<Playing>,
    state: PlayState,
    volume: u8,
    /// The room's volume as a gain (f32 bits), for its nodes: they play the
    /// house's sound but at their own room's volume (`node_audio::stream`).
    node_gain: Arc<AtomicU32>,
    crossfade: u8,
    skip_requested_by: Option<i64>,
    /// The skip asked for also counts against the song: 0 no, 1 someone chose
    /// "play less", 2 the room's skip votes did (counts double).
    skip_play_less: u8,
    /// People who voted to skip the song playing.
    skip_votes: HashSet<i64>,
    /// Votes that skip a song; 0 when skip voting is off.
    skip_votes_needed: u32,
    /// Songs started so far, to count songs since someone's skip vote.
    songs_started: u64,
    /// The song (by `songs_started`) each person last voted to skip. They
    /// sit out the next one, so one guest can't vote down every song.
    skip_voted_on: HashMap<i64, u64>,
    /// Songs End party sent away: they end as played, not as skips.
    ended_quietly: u8,
    output: OutputStatus,
    last_position_second: Option<u64>,
    /// The playlist feeding the music, if any.
    active: Option<PlaylistRef>,
    /// Last song the active playlist played (for in-order playback).
    cursor: Option<i64>,
    /// Song to play next from the playlist ("play from here").
    start_at: Option<i64>,
    replay_gain: ReplayGain,
    equalizer: EqualizerSettings,
    /// Picks radio songs (set once the server's sound index exists).
    mixer: Option<Arc<dyn Mixer>>,
    /// Knows which songs are copies of one another.
    copies: Option<Arc<dyn Copies>>,
    /// Fetches linked servers' songs before they play.
    linked_files: Option<Arc<dyn LinkedFiles>>,
    /// The party mode that's on, if any: what's banned and leaned into.
    mode: Arc<RunningMode>,
    /// The radio, while it's the active "playlist".
    radio: Option<Radio>,
    /// Each song's party weight, and when it was read.
    party: Option<(Instant, HashMap<i64, f32>)>,
    /// The song to carry on with after a restart, until it's sent.
    resuming: Option<Pending>,
    /// Last position saved for the song playing, in whole seconds.
    saved_second: Option<u64>,
    /// Songs planned ahead that nodes asked for, and when they last asked.
    plan_wish: Option<(usize, Instant)>,
    /// The mood dial is in use.
    mood_on: bool,
    /// Where the mood dial is.
    mood: mood::Mood,
}

#[derive(Debug, thiserror::Error)]
pub enum QueueError {
    #[error(transparent)]
    Add(#[from] AddRequestError),
    #[error("not found")]
    NotFound,
    #[error("that's not available at this party")]
    NotAtThisParty,
    #[error("you can only remove your own requests")]
    NotYours,
    #[error("nothing is playing")]
    NothingPlaying,
    #[error("skip voting is off")]
    SkipVotesOff,
    #[error("you can vote to skip again after this song")]
    SkipResting,
    #[error(transparent)]
    Store(#[from] djinn_store::StoreError),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

/// A setting's key for `room`: Main's own key for Main, a prefixed one for
/// the others (each room has its own playlist, volume, rules).
pub fn room_key(room: i64, key: &str) -> String {
    if room == djinn_store::MAIN_ROOM {
        key.to_owned()
    } else {
        format!("room{room}.{key}")
    }
}

/// A number setting for `room`, falling back to Main's when the room has
/// none of its own (so a new room starts with the house rules).
pub async fn room_number(store: &Store, room: i64, key: &str, default: i64) -> anyhow::Result<i64> {
    if room != djinn_store::MAIN_ROOM {
        if let Some(value) = store.get_setting(&room_key(room, key)).await? {
            if let Ok(n) = value.trim().parse() {
                return Ok(n);
            }
        }
    }
    settings::number(store, key, default).await
}

impl Jukebox {
    /// Main's jukebox.
    pub async fn new(
        store: Store,
        engine: EngineSink,
        events: broadcast::Sender<ServerEvent>,
    ) -> anyhow::Result<Self> {
        Self::for_room(store, djinn_store::MAIN_ROOM, engine, events).await
    }

    /// The jukebox for one room, with that room's queue and settings.
    pub async fn for_room(
        store: Store,
        room: i64,
        engine: EngineSink,
        events: broadcast::Sender<ServerEvent>,
    ) -> anyhow::Result<Self> {
        let volume = room_number(&store, room, VOLUME, DEFAULT_VOLUME)
            .await?
            .clamp(0, 100) as u8;
        let cursor = settings::number(&store, &room_key(room, PLAYLIST_CURSOR), 0).await?;
        let crossfade = room_number(&store, room, CROSSFADE, 0)
            .await?
            .clamp(0, i64::from(djinn_engine::MAX_CROSSFADE_SECS)) as u8;
        let skip_votes_needed = room_number(&store, room, SKIP_VOTES, 0)
            .await?
            .clamp(0, 100) as u32;
        let replay_gain = ReplayGain {
            mode: ReplayGainMode::parse(
                store
                    .get_setting(REPLAY_GAIN_MODE)
                    .await?
                    .as_deref()
                    .unwrap_or_default(),
            ),
            preamp_db: store
                .get_setting(REPLAY_GAIN_PREAMP)
                .await?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
        };
        let mood_on = settings::flag(&store, MOOD_DIAL, true).await?;
        let saved_equalizer = store.get_setting(EQUALIZER_SETTING).await?;
        let equalizer = parse_equalizer(saved_equalizer.as_deref());
        let mut seed = [0u8; 8];
        getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("no system randomness: {e}"))?;
        let mut jukebox = Self {
            store,
            engine,
            events,
            bag: ShuffleBag::default(),
            rng: StdRng::seed_from_u64(u64::from_le_bytes(seed)),
            queued: None,
            replaced: VecDeque::new(),
            in_flight: VecDeque::new(),
            planned: VecDeque::new(),
            playing: None,
            ending: Vec::new(),
            state: PlayState::Idle,
            volume,
            node_gain: Arc::new(AtomicU32::new(gain(volume).to_bits())),
            crossfade,
            skip_requested_by: None,
            skip_play_less: 0,
            skip_votes: HashSet::new(),
            skip_votes_needed,
            songs_started: 0,
            room,
            skip_voted_on: HashMap::new(),
            ended_quietly: 0,
            output: OutputStatus::default(),
            last_position_second: None,
            active: None,
            cursor: (cursor > 0).then_some(cursor),
            start_at: None,
            replay_gain,
            equalizer,
            mixer: None,
            copies: None,
            linked_files: None,
            mode: Arc::default(),
            radio: None,
            party: None,
            resuming: None,
            saved_second: None,
            plan_wish: None,
            mood_on,
            mood: mood::Mood::default(),
        };
        (jukebox.engine)(Command::SetVolume(gain(volume)));
        (jukebox.engine)(Command::SetCrossfade(u32::from(crossfade)));
        (jukebox.engine)(Command::SetEqualizer(equalizer.engine_config()));
        jukebox.load_active().await?;
        jukebox.load_resume().await?;
        Ok(jukebox)
    }

    /// Picks up the song a restart cut off; it goes to the engine first.
    async fn load_resume(&mut self) -> anyhow::Result<()> {
        let saved = self.store.get_setting(&room_key(self.room, RESUME)).await?;
        let Some(resume) = saved.and_then(|s| serde_json::from_str::<Resume>(&s).ok()) else {
            return Ok(());
        };
        let Some(track) = self.store.track(resume.track_id).await? else {
            return Ok(());
        };
        if resume.paused {
            (self.engine)(Command::Pause);
        }
        tracing::info!(
            track = resume.track_id,
            position_ms = resume.position_ms,
            "carrying on where playback was"
        );
        self.resuming = Some(Pending {
            track,
            source: resume.source,
            request_id: None,
            requested_by: resume.requested_by,
            backers: resume.backers,
            resume: Some((resume.play_event, resume.position_ms)),
        });
        Ok(())
    }

    /// The song a restart cut off hasn't started again yet.
    fn carrying_on(&self) -> bool {
        self.resuming.is_some()
            || self.queued.as_ref().is_some_and(|q| q.resume.is_some())
            || self.in_flight.iter().any(|p| p.resume.is_some())
    }

    /// Saves the song playing and how far it got, or that nothing is.
    pub async fn save_resume(&mut self) -> anyhow::Result<()> {
        let resume = self.playing.as_ref().map(|p| Resume {
            track_id: p.pending.track.id,
            source: p.pending.source,
            requested_by: p.pending.requested_by.clone(),
            backers: p.pending.backers.clone(),
            play_event: p.play_event,
            position_ms: p.position_ms,
            paused: self.state == PlayState::Paused,
        });
        match resume {
            Some(resume) => {
                self.store
                    .set_setting(
                        &room_key(self.room, RESUME),
                        &serde_json::to_string(&resume)?,
                    )
                    .await?
            }
            // Until it plays again, keep what a restart cut off.
            None if self.carrying_on() => {}
            None => {
                self.store
                    .set_setting(&room_key(self.room, RESUME), "")
                    .await?
            }
        }
        Ok(())
    }

    pub fn now_playing(&self) -> NowPlaying {
        NowPlaying {
            current: self.playing.as_ref().map(|p| p.pending.entry()),
            position_ms: self.playing.as_ref().map_or(0, |p| p.position_ms),
            up_next: self
                .in_flight
                .front()
                .or(self.queued.as_ref())
                .map(Pending::entry),
            later: self
                .planned
                .iter()
                .take(PLAN_AHEAD)
                .map(Pending::entry)
                .collect(),
        }
    }

    /// How many auto mix songs to plan: PLAN_AHEAD, or more while nodes ask
    /// to keep more ready.
    fn plan_len(&self) -> usize {
        match self.plan_wish {
            Some((n, at)) if at.elapsed().as_secs() < PLAN_WISH_SECS => {
                n.clamp(PLAN_AHEAD, MAX_PLAN)
            }
            _ => PLAN_AHEAD,
        }
    }

    /// A node wants `more` auto mix songs planned (beyond what's queued), to
    /// keep them ready. The largest ask from the last PLAN_WISH_SECS counts.
    /// Returns every planned song, in order.
    pub async fn plan_for_nodes(&mut self, more: usize) -> anyhow::Result<Vec<i64>> {
        let more = more.min(MAX_PLAN);
        self.plan_wish = Some(match self.plan_wish {
            Some((n, at)) if at.elapsed().as_secs() < PLAN_WISH_SECS / 2 => (n.max(more), at),
            _ => (more, Instant::now()),
        });
        self.top_up_plan().await?;
        Ok(self.planned.iter().map(|p| p.track.id).collect())
    }

    /// The room's own volume, 0 to 100.
    pub fn volume(&self) -> u8 {
        self.volume
    }

    /// The room's volume as a gain, kept current, for its nodes.
    pub fn node_gain(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.node_gain)
    }

    pub fn player_state(&self) -> PlayerState {
        PlayerState {
            state: self.state,
            volume: self.volume,
            crossfade_secs: self.crossfade,
            playlist: self.active.clone(),
            skip_votes: u32::try_from(self.skip_votes.len()).unwrap_or(u32::MAX),
            skip_voters: self.skip_votes.iter().copied().collect(),
            skip_votes_needed: self.skip_votes_needed,
            skip_resting: self
                .skip_voted_on
                .iter()
                .filter(|&(_, &song)| song + 1 == self.songs_started)
                .map(|(&user, _)| user)
                .collect(),
        }
    }

    pub fn active_playlist(&self) -> Option<i64> {
        self.active.as_ref().map(|p| p.id)
    }

    pub fn output_status(&self) -> OutputStatus {
        self.output.clone()
    }

    pub fn replay_gain(&self) -> ReplayGain {
        self.replay_gain
    }

    pub fn equalizer(&self) -> EqualizerSettings {
        self.equalizer
    }

    pub fn set_equalizer(&mut self, equalizer: EqualizerSettings) {
        self.equalizer = equalizer;
        (self.engine)(Command::SetEqualizer(equalizer.engine_config()));
    }

    /// Applies from the next song on.
    pub fn set_replay_gain(&mut self, replay_gain: ReplayGain) {
        self.replay_gain = replay_gain;
    }

    /// Replaces the engine's outputs.
    pub fn set_outputs(&self, outputs: Vec<djinn_engine::OutputConfig>) {
        (self.engine)(Command::SetOutputs(outputs));
    }

    /// Queues a request. Admins, users marked unlimited, and roles with
    /// unlimited requests skip the per-person limit and the queue cap.
    pub async fn add_request(
        &mut self,
        user: &User,
        track_id: i64,
        origin: &RequestOrigin,
    ) -> Result<(QueueItem, RequestOutcome), QueueError> {
        if !self.allowed(track_id) {
            return Err(QueueError::NotAtThisParty);
        }
        let unlimited = user.is_admin()
            || user.unlimited
            || self.store.permissions(user).await?.unlimited_requests;
        let limits = if unlimited {
            RequestLimits::default()
        } else {
            let cap = room_number(&self.store, self.room, MAX_QUEUE, 0).await?;
            RequestLimits {
                per_user: Some(
                    room_number(
                        &self.store,
                        self.room,
                        PER_USER_LIMIT,
                        DEFAULT_PER_USER_LIMIT,
                    )
                    .await?,
                ),
                queue_cap: (cap > 0).then_some(cap),
            }
        };
        let added = self
            .store
            .add_request(self.room, track_id, user.id, limits, origin)
            .await?;
        self.queue_changed().await?;
        Ok(added)
    }

    /// Queues several songs in order (admin: no limits). Songs already in
    /// the queue, or banned by the party mode, are skipped. Returns how many were added.
    pub async fn add_requests(
        &mut self,
        admin: &User,
        track_ids: &[i64],
        origin: &RequestOrigin,
    ) -> Result<usize, QueueError> {
        let mut added = 0;
        for &id in track_ids.iter().filter(|&&id| self.allowed(id)) {
            match self
                .store
                .add_request(self.room, id, admin.id, RequestLimits::default(), origin)
                .await
            {
                Ok(_) => added += 1,
                Err(
                    AddRequestError::AlreadyQueued
                    | AddRequestError::AlreadyYours
                    | AddRequestError::NotFound,
                ) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if added > 0 {
            self.queue_changed().await?;
        }
        Ok(added)
    }

    /// People take themselves off a request: a backer steps back, and the
    /// requester hands it to the first backer (or it goes, if nobody else
    /// wanted it). Admins remove anyone's request outright.
    pub async fn remove_request(&mut self, user: &User, id: i64) -> Result<(), QueueError> {
        if self.store.queue_item(id).await?.is_none() {
            return Err(QueueError::NotFound);
        }
        match self.store.withdraw_request(id, user.id).await? {
            Withdrawal::NotInvolved if user.is_admin() => {
                self.store.remove_request(id).await?;
            }
            Withdrawal::NotInvolved => return Err(QueueError::NotYours),
            Withdrawal::Unbacked | Withdrawal::HandedOver | Withdrawal::Removed => {}
        }
        self.queue_changed().await?;
        Ok(())
    }

    pub async fn move_request(&mut self, id: i64, index: usize) -> Result<(), QueueError> {
        if !self.store.move_request(id, index).await? {
            return Err(QueueError::NotFound);
        }
        self.queue_changed().await?;
        Ok(())
    }

    /// Empties the request queue (Admin > System).
    pub async fn clear_queue(&mut self) -> anyhow::Result<()> {
        self.store.clear_queue().await?;
        self.queue_changed().await
    }

    pub fn play(&self) {
        (self.engine)(Command::Play);
    }

    /// Ends the party in this room: the auto mix switches off, the song
    /// stops and the room is left idle, not paused, so background work can
    /// run. The caller empties the request queue first. Nothing counts as a
    /// skip.
    pub async fn end_party(&mut self) -> anyhow::Result<()> {
        // Not even the song a restart cut off carries on.
        self.resuming = None;
        self.clear_next()?;
        self.store
            .set_setting(&room_key(self.room, ACTIVE_PLAYLIST), "0")
            .await?;
        self.load_active().await?;
        self.queue_changed().await?;
        // With nothing lined up, a skip ends the song at once (no fade).
        let going = usize::from(self.playing.is_some()) + self.in_flight.len();
        self.ended_quietly = u8::try_from(going).unwrap_or(u8::MAX);
        for _ in 0..going {
            (self.engine)(Command::Skip);
        }
        (self.engine)(Command::Play);
        self.skip_votes.clear();
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    /// Plays the speaker sync tone (a file of evenly spaced clicks) while
    /// nothing else is lined up. The tone is never a song: nothing is
    /// recorded. False if music is playing or lined up.
    pub fn play_tone(&mut self, path: PathBuf) -> bool {
        if self.playing.is_some() || self.queued.is_some() || !self.in_flight.is_empty() {
            return false;
        }
        (self.engine)(Command::SetNext(Some(djinn_engine::Track {
            id: TrackId(TONE_ID),
            path,
            gapless: false,
            gain: 1.0,
            start_ms: 0,
        })));
        (self.engine)(Command::Play);
        true
    }

    pub fn pause(&self) {
        (self.engine)(Command::Pause);
    }

    pub fn skip(&mut self, by: &User) {
        self.skip_requested_by = Some(by.id);
        self.skip_play_less = 0;
        (self.engine)(Command::Skip);
    }

    /// Plays the song again from its start: it goes next and the one
    /// playing is sent away. False when nothing is playing.
    pub async fn restart_song(&mut self, by: &User) -> anyhow::Result<bool> {
        let Some(playing) = self.playing.as_ref() else {
            return Ok(false);
        };
        let mut again = playing.pending.clone();
        again.resume = None;
        // Its request was taken off the queue when it started.
        again.request_id = None;
        if self.send_next(again).await? != Sent::Yes {
            return Ok(false);
        }
        self.skip(by);
        Ok(true)
    }

    /// Skips and counts it against the song: the auto mix and radio play it
    /// (and, in radio, songs like it) less. A plain skip doesn't.
    pub fn skip_play_less(&mut self, by: &User) {
        self.skip_requested_by = Some(by.id);
        self.skip_play_less = 1;
        (self.engine)(Command::Skip);
    }

    pub fn set_skip_votes_needed(&mut self, needed: u32) {
        self.skip_votes_needed = needed;
        self.send(ServerEvent::PlayerState(self.player_state()));
    }

    /// A vote to skip the song playing. Admins skip at once, and so does
    /// whoever requested it if nobody else asked for it too. Returns
    /// whether it skipped.
    pub fn vote_skip(&mut self, user: &User) -> Result<bool, QueueError> {
        let Some(playing) = self.playing.as_ref() else {
            return Err(QueueError::NothingPlaying);
        };
        let own = playing
            .pending
            .requested_by
            .as_ref()
            .is_some_and(|(id, _)| *id == user.id)
            && playing.pending.backers.is_empty();
        if user.is_admin() || own {
            self.skip(user);
            return Ok(true);
        }
        if self.skip_votes_needed == 0 {
            return Err(QueueError::SkipVotesOff);
        }
        if self.skip_votes.contains(&user.id) {
            return Ok(false);
        }
        if self
            .skip_voted_on
            .get(&user.id)
            .is_some_and(|&song| song + 1 == self.songs_started)
        {
            return Err(QueueError::SkipResting);
        }
        self.skip_voted_on.insert(user.id, self.songs_started);
        self.skip_votes.insert(user.id);
        let skipped = self.skip_votes.len() >= self.skip_votes_needed as usize;
        if skipped {
            // The room voted it away: that counts against the song, twice as
            // much as one person choosing "play less".
            self.skip_requested_by = Some(user.id);
            self.skip_play_less = 2;
            (self.engine)(Command::Skip);
        }
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(skipped)
    }

    /// Crossfade for upcoming transitions, in seconds (0 for gapless).
    pub async fn set_crossfade(&mut self, secs: u8) -> anyhow::Result<()> {
        self.crossfade = secs.min(djinn_engine::MAX_CROSSFADE_SECS as u8);
        (self.engine)(Command::SetCrossfade(u32::from(self.crossfade)));
        self.store
            .set_setting(&room_key(self.room, CROSSFADE), &self.crossfade.to_string())
            .await?;
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    pub async fn set_volume(&mut self, volume: u8) -> anyhow::Result<()> {
        self.volume = volume.min(100);
        (self.engine)(Command::SetVolume(gain(self.volume)));
        self.node_gain
            .store(gain(self.volume).to_bits(), Ordering::Release);
        self.store
            .set_setting(&room_key(self.room, VOLUME), &self.volume.to_string())
            .await?;
        self.send(ServerEvent::PlayerState(self.player_state()));
        Ok(())
    }

    pub async fn on_engine_event(&mut self, event: EngineEvent) -> anyhow::Result<()> {
        // The sync tone isn't a song, and a quiet room stays quiet after it
        // (a request made meanwhile still follows it).
        let tone = matches!(
            event,
            EngineEvent::NextNeeded {
                after: Some(TrackId(TONE_ID))
            } | EngineEvent::TrackStarted {
                id: TrackId(TONE_ID)
            } | EngineEvent::TrackEnded {
                id: TrackId(TONE_ID),
                ..
            } | EngineEvent::TrackError {
                id: TrackId(TONE_ID),
                ..
            } | EngineEvent::Position {
                id: TrackId(TONE_ID),
                ..
            }
        );
        if tone {
            return Ok(());
        }
        match event {
            EngineEvent::NextNeeded { after } => {
                if let Some(TrackId(id)) = after {
                    let taken = if self.queued.as_ref().is_some_and(|q| q.track.id == id) {
                        self.queued.take()
                    } else {
                        // Replaced after the engine had already taken it.
                        let late = self
                            .replaced
                            .iter()
                            .position(|p| p.track.id == id)
                            .and_then(|i| self.replaced.remove(i));
                        // It went back into the plan when it was replaced.
                        if let Some(i) = self.planned.iter().position(|p| p.track.id == id) {
                            self.planned.remove(i);
                        }
                        late
                    };
                    if let Some(pending) = taken {
                        self.in_flight.push_back(pending);
                    }
                }
                self.refresh_next().await?;
                self.broadcast_now_playing();
            }
            EngineEvent::TrackStarted { id: TrackId(id) } => self.track_started(id).await?,
            EngineEvent::TrackEnded {
                id: TrackId(id),
                played_ms,
                reason,
            } => self.track_ended(id, played_ms, reason).await?,
            EngineEvent::TrackError {
                id: TrackId(id),
                error,
            } => {
                tracing::warn!(track = id, %error, "track failed");
                // Flag it so playlists show it and don't pick it again.
                if let Some(file) = self.store.song_file(id).await? {
                    crate::playlist_import::note_failure(&self.store, &file, &error).await?;
                } else if let Some(files) = &self.linked_files {
                    // A linked song's copy: fetched again next time.
                    files.broken(id);
                }
                if let Some(pending) = self.queued.take_if(|q| q.track.id == id) {
                    // Failed to open; drop a broken request so it isn't retried.
                    if let Some(request) = pending.request_id {
                        self.store.remove_request(request).await?;
                        self.broadcast_queue().await?;
                    }
                }
            }
            EngineEvent::Position {
                id: TrackId(id),
                ms,
            } => {
                if let Some(playing) = self.playing.as_mut().filter(|p| p.pending.track.id == id) {
                    let ms = playing.offset_ms + ms;
                    playing.position_ms = ms;
                    let second = ms / 1000;
                    if self.last_position_second != Some(second) {
                        self.last_position_second = Some(second);
                        self.send(ServerEvent::Position {
                            track_id: id,
                            position_ms: ms,
                        });
                    }
                    if second % RESUME_EVERY_SECS == 0 && self.saved_second != Some(second) {
                        self.saved_second = Some(second);
                        self.save_resume().await?;
                    }
                }
            }
            EngineEvent::StateChanged(state) => {
                self.state = match state {
                    EngineState::Idle => PlayState::Idle,
                    EngineState::Playing => PlayState::Playing,
                    EngineState::Paused => PlayState::Paused,
                };
                self.send(ServerEvent::PlayerState(self.player_state()));
                self.save_resume().await?;
            }
            EngineEvent::Outputs(list) => {
                self.output = OutputStatus::from_engine(&list);
                self.send(ServerEvent::OutputStatus(self.output.clone()));
            }
        }
        Ok(())
    }

    async fn track_started(&mut self, id: i64) -> anyhow::Result<()> {
        // Anything ahead of it was skipped before it became audible.
        while self.in_flight.front().is_some_and(|p| p.track.id != id) {
            self.in_flight.pop_front();
        }
        let Some(pending) = self.in_flight.pop_front() else {
            tracing::warn!(track = id, "unexpected track started");
            return Ok(());
        };
        if let Some(request) = pending.request_id {
            self.store.remove_request(request).await?;
            self.broadcast_queue().await?;
        }
        if pending.source == PlaySource::Pool {
            self.cursor = Some(id);
            self.store
                .set_setting(&room_key(self.room, PLAYLIST_CURSOR), &id.to_string())
                .await?;
        }
        // A song carried on after a restart keeps its play.
        let (play_event, offset_ms) = match pending.resume {
            Some(resumed) => resumed,
            None => (
                self.store
                    .start_play_event(
                        self.room,
                        id,
                        pending.source,
                        pending.requested_by.as_ref().map(|(id, _)| *id),
                    )
                    .await?,
                0,
            ),
        };
        // During a crossfade the previous song is still fading out.
        if let Some(previous) = self.playing.take() {
            self.ending.push(previous);
        }
        self.playing = Some(Playing {
            pending,
            play_event,
            position_ms: offset_ms,
            offset_ms,
        });
        self.last_position_second = None;
        self.saved_second = None;
        self.save_resume().await?;
        self.broadcast_now_playing();
        self.songs_started += 1;
        let songs = self.songs_started;
        // Only last song's voters still sit out (this one).
        let resting = self.skip_voted_on.len();
        self.skip_voted_on.retain(|_, song| *song + 1 == songs);
        if !self.skip_votes.is_empty() || resting > 0 {
            self.skip_votes.clear();
            self.send(ServerEvent::PlayerState(self.player_state()));
        }
        Ok(())
    }

    async fn track_ended(
        &mut self,
        id: i64,
        played_ms: u64,
        reason: EndReason,
    ) -> anyhow::Result<()> {
        let mut skipped = reason == EndReason::Skipped;
        if skipped && self.ended_quietly > 0 {
            self.ended_quietly -= 1;
            skipped = false;
            self.skip_requested_by = None;
        }
        let skipped_by = if skipped {
            self.skip_requested_by.take()
        } else {
            None
        };
        let play_less = if skipped {
            i64::from(std::mem::take(&mut self.skip_play_less))
        } else {
            0
        };
        let finished = match self.playing.take_if(|p| p.pending.track.id == id) {
            Some(playing) => Some(playing),
            None => self
                .ending
                .iter()
                .position(|p| p.pending.track.id == id)
                .map(|i| self.ending.remove(i)),
        };
        if let Some(playing) = finished {
            self.store
                .finish_play_event(
                    playing.play_event,
                    i64::try_from(playing.offset_ms + played_ms).unwrap_or(i64::MAX),
                    skipped,
                    skipped_by,
                    play_less,
                )
                .await?;
            self.save_resume().await?;
            self.broadcast_now_playing();
        } else if let Some(i) = self.in_flight.iter().position(|p| p.track.id == id) {
            // Skipped before it became audible.
            if let Some(pending) = self.in_flight.remove(i) {
                if let Some(request) = pending.request_id {
                    self.store.remove_request(request).await?;
                    self.broadcast_queue().await?;
                }
            }
            self.broadcast_now_playing();
        }
        Ok(())
    }

    async fn queue_changed(&mut self) -> anyhow::Result<()> {
        self.refresh_next().await?;
        self.broadcast_queue().await?;
        self.broadcast_now_playing();
        Ok(())
    }

    /// Makes sure the engine's next slot holds the right track: the first
    /// request not already on its way, otherwise the active playlist's next
    /// song. Then plans the auto mix's next few songs.
    async fn refresh_next(&mut self) -> anyhow::Result<()> {
        self.refresh_slot().await?;
        self.top_up_plan().await?;
        self.fetch_ahead().await
    }

    async fn refresh_slot(&mut self) -> anyhow::Result<()> {
        // The song a restart cut off goes first, whatever else is waiting.
        if self.queued.as_ref().is_some_and(|q| q.resume.is_some()) {
            return Ok(());
        }
        if self.queued.is_none() {
            if let Some(resumed) = self.resuming.take() {
                if self.send_next(resumed).await? == Sent::Yes {
                    return Ok(());
                }
            }
        }
        for _ in 0..5 {
            let in_flight: Vec<i64> = self.in_flight.iter().filter_map(|p| p.request_id).collect();
            let queue = self.store.queue(self.room).await?;
            // A linked song still on its way lets the next request go first.
            let ids: Vec<i64> = queue.iter().map(|q| q.track.id).collect();
            let not_here = self.not_here_yet(&ids).await?;
            let head = queue
                .into_iter()
                .find(|q| !in_flight.contains(&q.id) && !not_here.contains(&q.track.id));

            let candidate = match (head, &self.queued) {
                (Some(head), Some(q)) if q.request_id == Some(head.id) => return Ok(()),
                (Some(head), _) => Pending {
                    requested_by: Some((head.user_id, head.username.clone())),
                    backers: head.backers.clone(),
                    request_id: Some(head.id),
                    source: PlaySource::Request,
                    track: head.track,
                    resume: None,
                },
                (None, Some(q)) if q.source == PlaySource::Pool => {
                    // Radio's pool shifts as it goes; what it drew stays.
                    if self.weighted() && self.start_at.is_none() && self.allowed(q.track.id) {
                        return Ok(());
                    }
                    let pool = self.auto_mix().await?;
                    if pool.iter().any(|(id, _)| *id == q.track.id) && self.start_at.is_none() {
                        return Ok(());
                    }
                    // The playlist changed under it: so did the plan.
                    self.clear_plan();
                    match self.draw(&pool).await? {
                        Some(track) => track,
                        None => return self.clear_next(),
                    }
                }
                (None, _) => {
                    let pool = self.auto_mix().await?;
                    match self.take_planned(&pool) {
                        Some(track) => track,
                        None => match self.draw(&pool).await? {
                            Some(track) => track,
                            None => return self.clear_next(),
                        },
                    }
                }
            };

            match self.send_next(candidate.clone()).await? {
                Sent::Yes => return Ok(()),
                Sent::Gone => {}
                // An auto mix song from a linked server that isn't here
                // yet plays a little later.
                Sent::NotYet => {
                    if candidate.source == PlaySource::Pool {
                        self.planned.push_back(candidate);
                    }
                }
            }
        }
        Ok(())
    }

    /// Puts `candidate` in the engine's next slot, unless its file has gone
    /// (a request for it is dropped) or, from a linked server, isn't here
    /// yet.
    async fn send_next(&mut self, candidate: Pending) -> anyhow::Result<Sent> {
        let path = match self.store.track_path(candidate.track.id).await? {
            Some(path) => PathBuf::from(path),
            None => match self.linked_file(candidate.track.id).await? {
                LinkedFile::Ready(path) => path,
                LinkedFile::Coming => return Ok(Sent::NotYet),
                LinkedFile::Failed => {
                    // The file vanished since the last scan, or a linked
                    // server couldn't send it.
                    if let Some(request) = candidate.request_id {
                        self.store.remove_request(request).await?;
                    }
                    return Ok(Sent::Gone);
                }
            },
        };
        if let Some(old) = self.queued.take() {
            // A request pushed an auto mix song back: it plays after the
            // requests, still in its place in the plan.
            if old.source == PlaySource::Pool && candidate.source == PlaySource::Request {
                self.planned.push_front(old.clone());
            }
            self.replaced.push_back(old);
            if self.replaced.len() > MAX_REPLACED {
                self.replaced.pop_front();
            }
        }
        // The song the engine plays before this one.
        let previous = self
            .in_flight
            .back()
            .or(self.playing.as_ref().map(|p| &p.pending));
        let gapless = previous.is_some_and(|p| follows_on_album(&p.track, &candidate.track));
        let gain = match self.replay_gain.mode {
            ReplayGainMode::Off => 1.0,
            _ => self
                .store
                .gain_info(candidate.track.id)
                .await?
                .map_or(1.0, |info| self.replay_gain.linear(&info)),
        };
        (self.engine)(Command::SetNext(Some(djinn_engine::Track {
            id: TrackId(candidate.track.id),
            path,
            gapless: gapless && candidate.resume.is_none(),
            gain,
            start_ms: candidate.resume.map_or(0, |(_, ms)| ms),
        })));
        self.queued = Some(candidate);
        Ok(Sent::Yes)
    }

    /// A song with no file in the library: a linked server's, or gone.
    async fn linked_file(&self, id: i64) -> anyhow::Result<LinkedFile> {
        let Some(files) = &self.linked_files else {
            return Ok(LinkedFile::Failed);
        };
        if self.store.linked_among(&[id]).await?.is_empty() {
            return Ok(LinkedFile::Failed);
        }
        Ok(files.file(id))
    }

    fn clear_next(&mut self) -> anyhow::Result<()> {
        if let Some(old) = self.queued.take() {
            self.replaced.push_back(old);
            (self.engine)(Command::SetNext(None));
        }
        Ok(())
    }

    async fn broadcast_queue(&self) -> anyhow::Result<()> {
        self.send(ServerEvent::QueueChanged(
            self.store.queue(self.room).await?,
        ));
        Ok(())
    }

    fn broadcast_now_playing(&self) {
        self.send(ServerEvent::NowPlaying(Box::new(self.now_playing())));
    }

    fn send(&self, event: ServerEvent) {
        // No subscribers is fine.
        let _ = self.events.send(event);
    }
}

/// What became of a song offered for the engine's next slot.
#[derive(Debug, PartialEq, Eq)]
enum Sent {
    Yes,
    Gone,
    NotYet,
}

/// Whether `next` is the following song on `previous`'s album (including
/// the first song of the next disc), so it should join without a
/// crossfade, as live albums and mixes are meant to.
fn follows_on_album(previous: &Track, next: &Track) -> bool {
    if previous.album_id.is_none() || previous.album_id != next.album_id {
        return false;
    }
    let (Some(prev_no), Some(next_no)) = (previous.track_no, next.track_no) else {
        return false;
    };
    let (prev_disc, next_disc) = (previous.disc_no.unwrap_or(1), next.disc_no.unwrap_or(1));
    (next_disc == prev_disc && next_no == prev_no + 1)
        || (next_disc == prev_disc + 1 && next_no == 1)
}

/// Perceptual volume curve: 0 to 100 maps to gain 0.0 to 1.0, squared.
fn gain(volume: u8) -> f32 {
    let v = f32::from(volume.min(100)) / 100.0;
    v * v
}

#[cfg(test)]
mod tests;
