use super::auto::{next_in_order, previous_playable};
use super::*;
use djinn_store::{EntryKind, Role, ScannedTrack};
use std::sync::{Arc, Mutex};

fn origin() -> RequestOrigin {
    RequestOrigin::default()
}

struct Harness {
    jukebox: Jukebox,
    sent: Arc<Mutex<Vec<Command>>>,
    store: Store,
    tracks: Vec<i64>,
    admin: User,
    user: User,
}

impl Harness {
    async fn new(pool_size: usize) -> Self {
        let store = Store::open_in_memory().await.unwrap();
        let tracks: Vec<ScannedTrack> = (0..pool_size + 3)
            .map(|i| ScannedTrack {
                path: format!("/m/{i}.flac"),
                title: format!("Song {i}"),
                ..Default::default()
            })
            .collect();
        store.save_scanned(&tracks).await.unwrap();
        let tracks: Vec<i64> = store
            .known_files()
            .await
            .unwrap()
            .iter()
            .map(|k| k.id)
            .collect();
        let admin = store.create_user("admin", "h", Role::Admin).await.unwrap();
        if pool_size > 0 {
            let list = store.create_playlist(admin.id, "Mix").await.unwrap();
            for &id in &tracks[..pool_size] {
                store
                    .add_playlist_entry(list.id, EntryKind::Track, id)
                    .await
                    .unwrap();
            }
            store
                .set_setting(ACTIVE_PLAYLIST, &list.id.to_string())
                .await
                .unwrap();
        }
        let user = store.create_user("guest", "h", Role::User).await.unwrap();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&sent);
        let (events, _) = broadcast::channel(64);
        let jukebox = Jukebox::new(
            store.clone(),
            Box::new(move |c| sink.lock().unwrap().push(c)),
            events,
        )
        .await
        .unwrap();
        Self {
            jukebox,
            sent,
            store,
            tracks,
            admin,
            user,
        }
    }

    async fn event(&mut self, event: EngineEvent) {
        self.jukebox.on_engine_event(event).await.unwrap();
    }

    /// The last track sent to the engine's next slot.
    fn last_next(&self) -> Option<i64> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|c| match c {
                Command::SetNext(t) => Some(t.as_ref().map(|t| t.id.0)),
                _ => None,
            })?
    }

    /// Simulates the engine taking the queued track and playing it.
    async fn play_next(&mut self) -> i64 {
        let id = self.last_next().unwrap();
        self.event(EngineEvent::NextNeeded {
            after: Some(TrackId(id)),
        })
        .await;
        self.event(EngineEvent::TrackStarted { id: TrackId(id) })
            .await;
        id
    }

    async fn finish(&mut self, id: i64) {
        self.event(EngineEvent::TrackEnded {
            id: TrackId(id),
            played_ms: 1000,
            reason: EndReason::Finished,
        })
        .await;
    }
}

#[tokio::test]
async fn equalizer_restores_and_reaches_the_engine() {
    let store = Store::open_in_memory().await.unwrap();
    let saved = EqualizerSettings {
        enabled: true,
        bands_db: [0.0, 6.0, 0.0, -3.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, -1.0, 0.0],
        output_gain_db: 2.0,
        ..EqualizerSettings::default()
    };
    store
        .set_setting(EQUALIZER_SETTING, &serde_json::to_string(&saved).unwrap())
        .await
        .unwrap();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let commands = Arc::clone(&sent);
    let (events, _) = broadcast::channel(16);
    let mut jukebox = Jukebox::new(
        store,
        Box::new(move |command| commands.lock().unwrap().push(command)),
        events,
    )
    .await
    .unwrap();
    assert_eq!(jukebox.equalizer().bands_db, saved.bands_db);
    assert!(sent.lock().unwrap().iter().any(|command| {
        matches!(command, Command::SetEqualizer(config) if config.enabled && config.bands_db == saved.bands_db && config.output_gain_db == 2.0)
    }));
    jukebox.set_equalizer(EqualizerSettings::default());
    assert!(
        matches!(sent.lock().unwrap().last(), Some(Command::SetEqualizer(config)) if !config.enabled)
    );
}

#[test]
fn five_band_settings_expand_without_losing_the_curve() {
    let restored = parse_equalizer(Some(r#"{"enabled":true,"bands_db":[6,-3,2,0,4]}"#));
    assert!(restored.enabled);
    assert_eq!(restored.bands_db.len(), 12);
    assert_eq!(restored.bands_db[0], 6.0);
    assert_eq!(restored.bands_db[3], -3.0);
    assert_eq!(restored.bands_db[5], 2.0);
    assert_eq!(restored.bands_db[7], 0.0);
    assert_eq!(restored.bands_db[10], 4.0);
    assert_eq!(restored.output_gain_db, 0.0);
}

#[tokio::test]
async fn skip_votes() {
    let mut h = Harness::new(3).await;
    let (admin, user) = (h.admin.clone(), h.user.clone());
    let other = h.store.create_user("other", "h", Role::User).await.unwrap();
    let skips = |h: &Harness| {
        h.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|c| matches!(c, Command::Skip))
            .count()
    };
    assert!(matches!(
        h.jukebox.vote_skip(&user),
        Err(QueueError::NothingPlaying)
    ));
    h.event(EngineEvent::NextNeeded { after: None }).await;
    h.play_next().await;

    assert!(matches!(
        h.jukebox.vote_skip(&user),
        Err(QueueError::SkipVotesOff)
    ));
    h.jukebox.set_skip_votes_needed(2);
    assert!(!h.jukebox.vote_skip(&user).unwrap());
    assert!(!h.jukebox.vote_skip(&user).unwrap(), "one vote each");
    assert_eq!(h.jukebox.player_state().skip_votes, 1);
    assert!(h.jukebox.vote_skip(&other).unwrap());
    assert_eq!(skips(&h), 1);

    // A new song starts with no votes, and last song's voters sit it
    // out.
    h.play_next().await;
    assert_eq!(h.jukebox.player_state().skip_votes, 0);
    let mut resting = h.jukebox.player_state().skip_resting;
    resting.sort();
    assert_eq!(resting, [user.id, other.id]);
    assert!(matches!(
        h.jukebox.vote_skip(&user),
        Err(QueueError::SkipResting)
    ));
    // The song after that, they can vote again.
    h.play_next().await;
    assert!(h.jukebox.player_state().skip_resting.is_empty());
    assert!(!h.jukebox.vote_skip(&user).unwrap());
    // Admins skip at once.
    assert!(h.jukebox.vote_skip(&admin).unwrap());
    assert_eq!(skips(&h), 2);
}

#[tokio::test]
async fn requester_can_skip_their_own_song_alone() {
    let mut h = Harness::new(0).await;
    let user = h.user.clone();
    let other = h.store.create_user("other", "h", Role::User).await.unwrap();
    h.jukebox
        .add_request(&user, h.tracks[0], &origin())
        .await
        .unwrap();
    h.event(EngineEvent::NextNeeded { after: None }).await;
    h.play_next().await;
    assert!(matches!(
        h.jukebox.vote_skip(&other),
        Err(QueueError::SkipVotesOff)
    ));
    assert!(h.jukebox.vote_skip(&user).unwrap());
}

#[tokio::test]
async fn replay_gain_reaches_the_engine() {
    let mut h = Harness::new(1).await;
    h.store
        .save_analysis(h.tracks[0], 1, 1, Some((-8.0, 0.5)), None, None)
        .await
        .unwrap();
    let gain_sent = |h: &Harness| {
        h.sent.lock().unwrap().iter().rev().find_map(|c| match c {
            Command::SetNext(Some(t)) => Some(t.gain),
            _ => None,
        })
    };
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert_eq!(gain_sent(&h), Some(1.0), "off by default");

    h.jukebox.set_replay_gain(ReplayGain {
        mode: ReplayGainMode::Track,
        preamp_db: 0.0,
    });
    h.event(EngineEvent::NextNeeded {
        after: Some(TrackId(h.tracks[0])),
    })
    .await;
    // -18 LUFS target from -8 LUFS: -10 dB.
    let gain = gain_sent(&h).unwrap();
    assert!((gain - 10f32.powf(-0.5)).abs() < 1e-4, "gain {gain}");
}

#[tokio::test]
async fn wild_play_draws_from_the_whole_library() {
    let mut h = Harness::new(0).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert_eq!(h.last_next(), None, "nothing to play yet");
    h.jukebox.play_playlist(WILD_PLAY, None).await.unwrap();
    assert_eq!(h.jukebox.player_state().playlist.unwrap().name, "Wild play");
    let mut seen = std::collections::HashSet::new();
    for _ in 0..h.tracks.len() {
        seen.insert(h.play_next().await);
    }
    assert_eq!(seen.len(), h.tracks.len(), "every song, none repeated");
}

/// (played, skipped) as the mixer was told, each time.
type Heard = Arc<Mutex<Vec<(Vec<i64>, Vec<i64>)>>>;

/// A mixer with a fixed pool that notes what it was told.
struct FixedMixer {
    pool: Vec<(i64, f32)>,
    heard: Heard,
}

impl Mixer for FixedMixer {
    fn radio(&self, _: &RadioSeed, played: &[i64], skipped: &[i64]) -> Vec<(i64, f32)> {
        self.heard
            .lock()
            .unwrap()
            .push((played.to_vec(), skipped.to_vec()));
        self.pool.clone()
    }
}

#[tokio::test]
async fn radio_plays_the_seed_then_songs_like_it() {
    let mut h = Harness::new(0).await;
    let pool = vec![(h.tracks[1], 1.0), (h.tracks[2], 1.0)];
    let heard: Heard = Arc::default();
    h.jukebox.set_mixer(Arc::new(FixedMixer {
        pool: pool.clone(),
        heard: Arc::clone(&heard),
    }));
    let seed = h.tracks[0];
    h.jukebox
        .start_radio(RadioSeed::Track { id: seed }, "Song 0".into())
        .await
        .unwrap();
    assert_eq!(
        h.jukebox.player_state().playlist.unwrap().name,
        "Radio: Song 0"
    );
    let first = h.play_next().await;
    assert_eq!(first, seed, "the seed song plays first");
    h.finish(first).await;
    let second = h.play_next().await;
    assert!(pool.iter().any(|(id, _)| *id == second));
    let admin = h.admin.clone();
    h.jukebox.skip_play_less(&admin);
    h.event(EngineEvent::TrackEnded {
        id: TrackId(second),
        played_ms: 500,
        reason: EndReason::Skipped,
    })
    .await;
    let third = h.play_next().await;
    assert!(pool.iter().any(|(id, _)| *id == third));
    assert_ne!(third, second, "the skipped song played recently");
    let (played, skipped) = heard.lock().unwrap().last().cloned().unwrap();
    assert_eq!(played, [seed], "what played through steers the radio");
    assert_eq!(
        skipped,
        [second],
        "and what was marked play less steers it away"
    );

    // It's still on after a restart.
    let (events, _) = broadcast::channel(4);
    let again = Jukebox::new(h.store.clone(), Box::new(|_| {}), events)
        .await
        .unwrap();
    assert_eq!(again.player_state().playlist.unwrap().name, "Radio: Song 0");
}

#[tokio::test]
async fn a_plain_skip_does_not_steer_radio_away() {
    let mut h = Harness::new(0).await;
    let heard: Heard = Arc::default();
    h.jukebox.set_mixer(Arc::new(FixedMixer {
        pool: vec![(h.tracks[1], 1.0), (h.tracks[2], 1.0)],
        heard: Arc::clone(&heard),
    }));
    h.jukebox
        .start_radio(RadioSeed::Track { id: h.tracks[0] }, "Song 0".into())
        .await
        .unwrap();
    let first = h.play_next().await;
    h.finish(first).await;
    let second = h.play_next().await;
    // Skipped, but only because the next song was wanted more.
    h.event(EngineEvent::TrackEnded {
        id: TrackId(second),
        played_ms: 500,
        reason: EndReason::Skipped,
    })
    .await;
    h.play_next().await;
    let (_, skipped) = heard.lock().unwrap().last().cloned().unwrap();
    assert!(skipped.is_empty(), "nothing is steered away from");
}

#[tokio::test]
async fn plays_from_pool_when_queue_empty() {
    let mut h = Harness::new(5).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    assert!(h.tracks[..5].contains(&first));
    assert_eq!(h.jukebox.now_playing().current.unwrap().track.id, first);
    assert_eq!(
        h.store
            .recent_track_ids(djinn_store::MAIN_ROOM, 5)
            .await
            .unwrap(),
        [first]
    );

    // The engine already has the next pool track lined up.
    let second = h.last_next().unwrap();
    assert_ne!(first, second);
}

#[tokio::test]
async fn request_preempts_queued_pool_track_and_leaves_queue_when_audible() {
    let mut h = Harness::new(5).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let pool_track = h.last_next().unwrap();

    let requested = h.tracks[6];
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, requested, &origin())
        .await
        .unwrap();
    assert_eq!(h.last_next(), Some(requested));
    assert_eq!(h.jukebox.now_playing().up_next.unwrap().track.id, requested);

    let started = h.play_next().await;
    assert_eq!(started, requested);
    assert!(h
        .store
        .queue(djinn_store::MAIN_ROOM)
        .await
        .unwrap()
        .is_empty());
    let now = h.jukebox.now_playing().current.unwrap();
    assert_eq!(now.requested_by.as_deref(), Some("guest"));

    // The displaced pool track comes right back.
    assert_eq!(h.last_next(), Some(pool_track));
}

#[tokio::test]
async fn request_replacing_a_track_the_engine_already_took() {
    let mut h = Harness::new(5).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let pool_track = h.last_next().unwrap();

    // The engine takes the pool track, but before its NextNeeded arrives
    // a request replaces it in the slot.
    let requested = h.tracks[6];
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, requested, &origin())
        .await
        .unwrap();
    h.event(EngineEvent::NextNeeded {
        after: Some(TrackId(pool_track)),
    })
    .await;
    // The request is still the engine's next track; nothing new was sent.
    assert_eq!(h.last_next(), Some(requested));

    h.event(EngineEvent::TrackStarted {
        id: TrackId(pool_track),
    })
    .await;
    assert_eq!(
        h.jukebox.now_playing().current.unwrap().track.id,
        pool_track
    );
    assert_eq!(
        h.store.queue(djinn_store::MAIN_ROOM).await.unwrap().len(),
        1,
        "request still waiting"
    );
    h.finish(pool_track).await;
    assert_eq!(h.play_next().await, requested);
    assert!(h
        .store
        .queue(djinn_store::MAIN_ROOM)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn per_user_limit_spares_admins() {
    let mut h = Harness::new(1).await;
    h.store.set_setting(PER_USER_LIMIT, "1").await.unwrap();
    let (user, admin) = (h.user.clone(), h.admin.clone());
    h.jukebox
        .add_request(&user, h.tracks[1], &origin())
        .await
        .unwrap();
    assert!(matches!(
        h.jukebox.add_request(&user, h.tracks[2], &origin()).await,
        Err(QueueError::Add(AddRequestError::LimitReached(1)))
    ));
    h.jukebox
        .add_request(&admin, h.tracks[2], &origin())
        .await
        .unwrap();
    h.jukebox
        .add_request(&admin, h.tracks[3], &origin())
        .await
        .unwrap();
}

#[tokio::test]
async fn queue_cap_spares_unlimited_users() {
    let mut h = Harness::new(1).await;
    h.store.set_setting(MAX_QUEUE, "1").await.unwrap();
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, h.tracks[1], &origin())
        .await
        .unwrap();
    let other = h.store.create_user("other", "h", Role::User).await.unwrap();
    assert!(matches!(
        h.jukebox.add_request(&other, h.tracks[2], &origin()).await,
        Err(QueueError::Add(AddRequestError::QueueFull(1)))
    ));
    h.store.set_unlimited(other.id, true).await.unwrap();
    let other = h.store.user(other.id).await.unwrap().unwrap();
    h.jukebox
        .add_request(&other, h.tracks[2], &origin())
        .await
        .unwrap();
    h.jukebox
        .add_request(&other, h.tracks[3], &origin())
        .await
        .unwrap();
}

#[tokio::test]
async fn only_owner_or_admin_removes_requests() {
    let mut h = Harness::new(1).await;
    let (user, admin) = (h.user.clone(), h.admin.clone());
    let (item, _) = h
        .jukebox
        .add_request(&admin, h.tracks[1], &origin())
        .await
        .unwrap();
    assert!(matches!(
        h.jukebox.remove_request(&user, item.id).await,
        Err(QueueError::NotYours)
    ));
    let (mine, _) = h
        .jukebox
        .add_request(&user, h.tracks[2], &origin())
        .await
        .unwrap();
    h.jukebox.remove_request(&user, mine.id).await.unwrap();
    h.jukebox.remove_request(&admin, item.id).await.unwrap();
    assert!(h
        .store
        .queue(djinn_store::MAIN_ROOM)
        .await
        .unwrap()
        .is_empty());
}

/// What "play less" level each play was recorded with, oldest first.
async fn play_less_levels(h: &Harness) -> Vec<i64> {
    djinn_store::sqlx::query_scalar("SELECT play_less FROM play_events ORDER BY id")
        .fetch_all(h.store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn only_chosen_skips_count_against_a_song_and_votes_count_most() {
    async fn end(h: &mut Harness, id: i64) {
        h.event(EngineEvent::TrackEnded {
            id: TrackId(id),
            played_ms: 3000,
            reason: EndReason::Skipped,
        })
        .await;
    }

    let mut h = Harness::new(4).await;
    let (admin, user) = (h.admin.clone(), h.user.clone());
    let other = h.store.create_user("other", "h", Role::User).await.unwrap();
    h.jukebox.set_skip_votes_needed(2);
    h.event(EngineEvent::NextNeeded { after: None }).await;
    // A plain skip: not now, but nothing against the song.
    let first = h.play_next().await;
    h.jukebox.skip(&admin);
    end(&mut h, first).await;
    // "Skip and play less" from one person.
    let second = h.play_next().await;
    h.jukebox.skip_play_less(&admin);
    end(&mut h, second).await;
    // The room's votes.
    let third = h.play_next().await;
    assert!(!h.jukebox.vote_skip(&user).unwrap());
    assert!(h.jukebox.vote_skip(&other).unwrap());
    end(&mut h, third).await;
    // An admin using the vote button skips at once: that's a plain skip.
    let fourth = h.play_next().await;
    assert!(h.jukebox.vote_skip(&admin).unwrap());
    end(&mut h, fourth).await;

    assert_eq!(play_less_levels(&h).await, [0, 1, 2, 0]);
}

#[tokio::test]
async fn skip_is_recorded_with_who_skipped() {
    let mut h = Harness::new(3).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let id = h.play_next().await;
    let admin = h.admin.clone();
    h.jukebox.skip(&admin);
    h.event(EngineEvent::TrackEnded {
        id: TrackId(id),
        played_ms: 4200,
        reason: EndReason::Skipped,
    })
    .await;
    let row: (i64, i64, Option<i64>) = djinn_store::sqlx::query_as(
        "SELECT played_ms, skipped, skipped_by FROM play_events WHERE track_id = ?",
    )
    .bind(id)
    .fetch_one(h.store.pool())
    .await
    .unwrap();
    assert_eq!(row, (4200, 1, Some(admin.id)));
}

#[tokio::test]
async fn end_party_stops_everything_without_counting_a_skip() {
    let mut h = Harness::new(3).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let id = h.play_next().await;
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, h.tracks[4], &origin())
        .await
        .unwrap();
    h.jukebox.pause();
    h.sent.lock().unwrap().clear();

    h.store.clear_queue().await.unwrap();
    h.jukebox.end_party().await.unwrap();
    {
        let sent = h.sent.lock().unwrap();
        // Nothing lined up, then the song sent away, then not paused.
        let next_cleared = sent
            .iter()
            .position(|c| matches!(c, Command::SetNext(None)))
            .expect("next slot emptied");
        let skip = sent
            .iter()
            .position(|c| matches!(c, Command::Skip))
            .expect("song stopped");
        assert!(next_cleared < skip);
        assert!(matches!(sent.last(), Some(Command::Play)));
    }
    assert_eq!(h.jukebox.active_playlist(), None);
    h.event(EngineEvent::TrackEnded {
        id: TrackId(id),
        played_ms: 4200,
        reason: EndReason::Skipped,
    })
    .await;
    let skipped: i64 =
        djinn_store::sqlx::query_scalar("SELECT skipped FROM play_events WHERE track_id = ?")
            .bind(id)
            .fetch_one(h.store.pool())
            .await
            .unwrap();
    assert_eq!(skipped, 0, "ending the party isn't a skip");
    // Asked what's next, it has nothing.
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert_eq!(h.last_next(), None);
    assert!(h.jukebox.now_playing().later.is_empty());
}

#[tokio::test]
async fn broken_request_is_dropped() {
    let mut h = Harness::new(2).await;
    let user = h.user.clone();
    let requested = h.tracks[3];
    h.jukebox
        .add_request(&user, requested, &origin())
        .await
        .unwrap();
    h.event(EngineEvent::TrackError {
        id: TrackId(requested),
        error: "corrupt".into(),
    })
    .await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert!(h
        .store
        .queue(djinn_store::MAIN_ROOM)
        .await
        .unwrap()
        .is_empty());
    assert!(h.tracks[..2].contains(&h.last_next().unwrap()));
}

#[tokio::test]
async fn empty_pool_and_queue_stays_idle() {
    let mut h = Harness::new(0).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert_eq!(h.last_next(), None);
    // A request starts playback.
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, h.tracks[0], &origin())
        .await
        .unwrap();
    assert_eq!(h.last_next(), Some(h.tracks[0]));
}

#[tokio::test]
async fn in_order_playlist_plays_in_order_and_loops() {
    let mut h = Harness::new(3).await;
    let list = h.jukebox.active_playlist().unwrap();
    h.store
        .update_playlist(list, None, Some(false))
        .await
        .unwrap();
    h.jukebox.auto_mix_changed().await.unwrap();
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let mut played = Vec::new();
    for _ in 0..4 {
        let id = h.play_next().await;
        played.push(id);
        h.finish(id).await;
    }
    assert_eq!(played, [h.tracks[0], h.tracks[1], h.tracks[2], h.tracks[0]]);
}

#[tokio::test]
async fn play_playlist_from_a_song() {
    let mut h = Harness::new(4).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    let list = h.jukebox.active_playlist().unwrap();
    h.store
        .update_playlist(list, None, Some(false))
        .await
        .unwrap();

    h.jukebox
        .play_playlist(list, Some(h.tracks[2]))
        .await
        .unwrap();
    assert_eq!(h.last_next(), Some(h.tracks[2]), "chosen song is next");
    let skipped = h
        .sent
        .lock()
        .unwrap()
        .iter()
        .any(|c| matches!(c, Command::Skip));
    assert!(skipped, "the playing playlist song makes way");

    h.finish(first).await;
    assert_eq!(h.play_next().await, h.tracks[2]);
    assert_eq!(h.last_next(), Some(h.tracks[3]), "then continues in order");

    h.jukebox.stop_auto_mix().await.unwrap();
    assert_eq!(h.last_next(), None, "no auto mix after stopping");
}

#[test]
fn order_wraps_and_restarts() {
    assert_eq!(next_in_order(&[1, 2, 3], Some(1)), Some(2));
    assert_eq!(next_in_order(&[1, 2, 3], Some(3)), Some(1));
    assert_eq!(next_in_order(&[1, 2, 3], Some(9)), Some(1));
    assert_eq!(next_in_order(&[], None), None);
}

#[test]
fn order_carries_on_past_a_song_that_stopped_working() {
    let order = [1, 2, 3, 4];
    assert_eq!(previous_playable(&order, &[1, 2, 4], 3), Some(2));
    assert_eq!(previous_playable(&order, &[2, 3, 4], 1), None);
    assert_eq!(previous_playable(&order, &[1, 4], 3), Some(1));
    assert_eq!(previous_playable(&order, &[1, 2], 9), None);
    assert_eq!(next_in_order(&[1, 2, 4], Some(2)), Some(4));
}

/// Gives a song a real but unplayable file, as a corrupted one would be.
async fn break_file(h: &Harness, id: i64) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("djinn-broken-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("broken.flac");
    std::fs::write(&path, b"not audio").unwrap();
    djinn_store::sqlx::query("UPDATE tracks SET path = ? WHERE id = ?")
        .bind(path.to_string_lossy().into_owned())
        .bind(id)
        .execute(h.store.pool())
        .await
        .unwrap();
    dir
}

#[tokio::test]
async fn a_song_that_fails_is_flagged_and_never_drawn_again() {
    let mut h = Harness::new(3).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let broken = h.last_next().unwrap();
    let dir = break_file(&h, broken).await;
    h.event(EngineEvent::TrackError {
        id: TrackId(broken),
        error: "corrupt".into(),
    })
    .await;
    h.event(EngineEvent::NextNeeded { after: None }).await;

    assert_eq!(h.store.problem_files().await.unwrap()[0].id, broken);
    for _ in 0..8 {
        let id = h.play_next().await;
        assert_ne!(id, broken);
        h.finish(id).await;
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn an_ordered_playlist_keeps_its_place_when_a_song_fails_midway() {
    let mut h = Harness::new(4).await;
    let list = h.store.playlists().await.unwrap()[0].id;
    h.store
        .update_playlist(list, None, Some(false))
        .await
        .unwrap();
    let (first, second, third) = (h.tracks[0], h.tracks[1], h.tracks[2]);
    h.jukebox.play_playlist(list, Some(first)).await.unwrap();
    assert_eq!(h.play_next().await, first);
    h.finish(first).await;
    assert_eq!(h.play_next().await, second);

    // It plays for a while, then the damage is reached.
    let dir = break_file(&h, second).await;
    h.event(EngineEvent::TrackError {
        id: TrackId(second),
        error: "corrupt".into(),
    })
    .await;
    h.event(EngineEvent::TrackEnded {
        id: TrackId(second),
        played_ms: 500,
        reason: EndReason::Error,
    })
    .await;
    h.jukebox.auto_mix_changed().await.unwrap();
    assert_eq!(h.last_next(), Some(third), "not back to the start");
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn crossfade_overlap_records_both_songs() {
    let mut h = Harness::new(3).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    // The next song starts while the first is still fading out.
    let second = h.play_next().await;
    assert_eq!(h.jukebox.now_playing().current.unwrap().track.id, second);
    h.event(EngineEvent::TrackEnded {
        id: TrackId(first),
        played_ms: 3000,
        reason: EndReason::Finished,
    })
    .await;
    assert_eq!(
        h.jukebox.now_playing().current.unwrap().track.id,
        second,
        "still playing"
    );
    let played: Option<i64> =
        djinn_store::sqlx::query_scalar("SELECT played_ms FROM play_events WHERE track_id = ?")
            .bind(first)
            .fetch_one(h.store.pool())
            .await
            .unwrap();
    assert_eq!(played, Some(3000), "the faded-out song's play was recorded");
}

#[test]
fn next_song_on_the_album_joins_gaplessly() {
    let track = |album: Option<i64>, disc: Option<i64>, no: Option<i64>| Track {
        id: 0,
        title: String::new(),
        artist: None,
        album: None,
        album_artist: None,
        artist_id: None,
        album_id: album,
        credits: Vec::new(),
        track_no: no,
        disc_no: disc,
        year: None,
        genre: None,
        duration_ms: None,
        art_hash: None,
        lyrics: 0,
        lyrics_ai: 0,
        lyrics_failed: 0,
        instrumental: 0,
    };
    assert!(follows_on_album(
        &track(Some(1), None, Some(3)),
        &track(Some(1), None, Some(4))
    ));
    assert!(follows_on_album(
        &track(Some(1), Some(1), Some(12)),
        &track(Some(1), Some(2), Some(1))
    ));
    assert!(!follows_on_album(
        &track(Some(1), None, Some(3)),
        &track(Some(1), None, Some(5))
    ));
    assert!(!follows_on_album(
        &track(Some(1), None, Some(3)),
        &track(Some(2), None, Some(4))
    ));
    assert!(!follows_on_album(
        &track(None, None, Some(3)),
        &track(None, None, Some(4))
    ));
}

#[tokio::test]
async fn crossfade_setting_reaches_the_engine() {
    let mut h = Harness::new(1).await;
    h.jukebox.set_crossfade(20).await.unwrap();
    assert_eq!(h.jukebox.player_state().crossfade_secs, 12, "capped");
    let sent = h.sent.lock().unwrap();
    assert!(sent.iter().any(|c| matches!(c, Command::SetCrossfade(12))));
}

#[tokio::test]
async fn start_over_sends_the_same_song_again_and_skips_to_it() {
    let mut h = Harness::new(0).await;
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, h.tracks[0], &origin())
        .await
        .unwrap();
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    h.event(EngineEvent::Position {
        id: TrackId(first),
        ms: 30_000,
    })
    .await;

    let admin = h.admin.clone();
    assert!(h.jukebox.restart_song(&admin).await.unwrap());
    let sent = h.sent.lock().unwrap();
    let again = sent.iter().rev().find_map(|c| match c {
        Command::SetNext(Some(t)) => Some((t.id.0, t.start_ms)),
        _ => None,
    });
    assert_eq!(again, Some((first, 0)), "the same song from the start");
    assert!(
        matches!(sent.last(), Some(Command::Skip)),
        "then skipped to"
    );
}

#[tokio::test]
async fn a_restart_carries_on_with_the_song_playing() {
    let mut h = Harness::new(0).await;
    let user = h.user.clone();
    for &track in &h.tracks[..2] {
        h.jukebox
            .add_request(&user, track, &origin())
            .await
            .unwrap();
    }
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    assert_eq!(first, h.tracks[0]);
    h.event(EngineEvent::Position {
        id: TrackId(first),
        ms: 15_000,
    })
    .await;

    // DJINN restarts on the same database.
    let sent = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&sent);
    let (events, _) = broadcast::channel(64);
    let mut jukebox = Jukebox::new(
        h.store.clone(),
        Box::new(move |c| sink.lock().unwrap().push(c)),
        events,
    )
    .await
    .unwrap();
    jukebox
        .on_engine_event(EngineEvent::NextNeeded { after: None })
        .await
        .unwrap();
    let next = sent.lock().unwrap().iter().rev().find_map(|c| match c {
        Command::SetNext(Some(t)) => Some((t.id.0, t.start_ms)),
        _ => None,
    });
    assert_eq!(next, Some((first, 15_000)), "the same song, where it was");

    for event in [
        EngineEvent::NextNeeded {
            after: Some(TrackId(first)),
        },
        EngineEvent::TrackStarted { id: TrackId(first) },
        EngineEvent::Position {
            id: TrackId(first),
            ms: 1_000,
        },
    ] {
        jukebox.on_engine_event(event).await.unwrap();
    }
    let now = jukebox.now_playing();
    let current = now.current.unwrap();
    assert_eq!(current.requested_by.as_deref(), Some("guest"));
    assert_eq!(
        now.position_ms, 16_000,
        "counted from the start of the song"
    );
    assert_eq!(
        now.up_next.unwrap().track.id,
        h.tracks[1],
        "the queue is still there"
    );

    jukebox
        .on_engine_event(EngineEvent::TrackEnded {
            id: TrackId(first),
            played_ms: 2_000,
            reason: EndReason::Finished,
        })
        .await
        .unwrap();
    assert_eq!(
        h.store.plays_since(0).await.unwrap(),
        [(first, false, false)],
        "one play, finished"
    );
}

/// Songs 0 and 1 are copies of each other.
struct PairCopies(i64, i64);

impl Copies for PairCopies {
    fn copies_of(&self, id: i64) -> Vec<i64> {
        if id == self.0 {
            vec![self.1]
        } else if id == self.1 {
            vec![self.0]
        } else {
            Vec::new()
        }
    }
}

#[tokio::test]
async fn the_auto_mix_skips_copies_of_songs_just_played() {
    for round in 0..8 {
        let mut h = Harness::new(4).await;
        h.jukebox
            .set_copies(Arc::new(PairCopies(h.tracks[0], h.tracks[1])));
        h.jukebox.load_active().await.unwrap();
        h.event(EngineEvent::NextNeeded { after: None }).await;
        let mut played = Vec::new();
        for _ in 0..3 {
            let id = h.play_next().await;
            played.push(id);
            h.finish(id).await;
        }
        let copies = played
            .iter()
            .filter(|&&id| id == h.tracks[0] || id == h.tracks[1])
            .count();
        assert_eq!(copies, 1, "round {round}: {played:?}");
    }
}

#[test]
fn copies_count_right_after_their_song() {
    let (recent, counted) = auto::with_copies(&[5, 0, 9], 2, &PairCopies(0, 1));
    assert_eq!(recent, [5, 0, 1, 9]);
    assert_eq!(counted, 3);
    let (recent, counted) = auto::with_copies(&[0], 5, &PairCopies(0, 1));
    assert_eq!((recent, counted), (vec![0, 1], 2));
}

/// What screens show as coming: the next song, then the plan.
fn coming(h: &Harness) -> Vec<i64> {
    let now = h.jukebox.now_playing();
    now.up_next
        .iter()
        .chain(now.later.iter())
        .map(|e| e.track.id)
        .collect()
}

#[tokio::test]
async fn planned_songs_play_in_the_order_shown() {
    let mut h = Harness::new(8).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let shown = coming(&h);
    assert_eq!(shown.len(), 1 + PLAN_AHEAD, "the next song and the plan");
    let unique: std::collections::HashSet<_> = shown.iter().collect();
    assert_eq!(unique.len(), shown.len(), "no repeats in the plan");
    let mut played = Vec::new();
    for _ in 0..shown.len() {
        let id = h.play_next().await;
        played.push(id);
        h.finish(id).await;
    }
    assert_eq!(played, shown);
}

#[tokio::test]
async fn nodes_asking_for_more_get_a_longer_plan_played_in_order() {
    let mut h = Harness::new(30).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let planned = h.jukebox.plan_for_nodes(12).await.unwrap();
    assert_eq!(planned.len(), 12, "planned as far as asked");
    let unique: std::collections::HashSet<_> = planned.iter().collect();
    assert_eq!(unique.len(), planned.len(), "no repeats in the plan");
    assert_eq!(
        h.jukebox.now_playing().later.len(),
        PLAN_AHEAD,
        "screens still get the usual few"
    );
    let first = h.play_next().await;
    h.finish(first).await;
    let mut played = Vec::new();
    for _ in 0..planned.len() {
        let id = h.play_next().await;
        played.push(id);
        h.finish(id).await;
    }
    assert_eq!(played, planned);
}

#[tokio::test]
async fn a_short_playlist_plans_no_further_than_itself() {
    let mut h = Harness::new(5).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let planned = h.jukebox.plan_for_nodes(20).await.unwrap();
    assert!(
        planned.len() < 5,
        "the plan stops where the playlist comes round"
    );
}

#[tokio::test]
async fn a_request_pushes_the_auto_mix_back_without_skipping_any() {
    let mut h = Harness::new(6).await;
    let list = h.jukebox.active_playlist().unwrap();
    h.store
        .update_playlist(list, None, Some(false))
        .await
        .unwrap();
    h.jukebox.auto_mix_changed().await.unwrap();
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let first = h.play_next().await;
    assert_eq!(first, h.tracks[0]);
    assert_eq!(coming(&h)[0], h.tracks[1]);

    // A song outside the playlist, asked for.
    let requested = h.tracks[7];
    let user = h.user.clone();
    h.jukebox
        .add_request(&user, requested, &origin())
        .await
        .unwrap();
    let shown = coming(&h);
    assert_eq!(shown[0], requested);
    assert_eq!(shown[1], h.tracks[1], "the bumped song comes right after");

    h.finish(first).await;
    let mut played = Vec::new();
    for _ in 0..4 {
        let id = h.play_next().await;
        played.push(id);
        h.finish(id).await;
    }
    assert_eq!(played, [requested, h.tracks[1], h.tracks[2], h.tracks[3]]);
}

#[tokio::test]
async fn a_short_playlist_plans_no_repeats() {
    let mut h = Harness::new(2).await;
    h.event(EngineEvent::NextNeeded { after: None }).await;
    let shown = coming(&h);
    let unique: std::collections::HashSet<_> = shown.iter().collect();
    assert_eq!(unique.len(), shown.len(), "{shown:?}");
}

/// Linked songs' files as a test says they stand.
#[derive(Default)]
struct FakeLinked {
    files: Mutex<HashMap<i64, LinkedFile>>,
    wanted: Mutex<Vec<i64>>,
}

impl LinkedFiles for FakeLinked {
    fn file(&self, track_id: i64) -> LinkedFile {
        self.files
            .lock()
            .unwrap()
            .get(&track_id)
            .cloned()
            .unwrap_or(LinkedFile::Coming)
    }
    fn want(&self, track_ids: &[i64]) {
        let mut wanted = self.wanted.lock().unwrap();
        for id in track_ids {
            if !wanted.contains(id) {
                wanted.push(*id);
            }
        }
    }
    fn broken(&self, track_id: i64) {
        self.files.lock().unwrap().remove(&track_id);
    }
}

async fn linked_song(store: &Store, their_id: i64) -> i64 {
    let save = djinn_store::LinkedSave {
        their_id,
        version: "v1".into(),
        track: ScannedTrack {
            path: format!("{}srv/0/{their_id}.flac", djinn_store::LINKED_PATH_PREFIX),
            title: format!("Theirs {their_id}"),
            size: 1,
            mtime: 1,
            ..Default::default()
        },
        loudness_lufs: None,
        loudness_peak: None,
    };
    store.save_linked_songs("srv", &[save]).await.unwrap();
    store
        .linked_kept("srv")
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.their_id == their_id)
        .unwrap()
        .track_id
}

#[tokio::test]
async fn a_linked_song_on_its_way_lets_the_next_request_go_first() {
    let mut h = Harness::new(0).await;
    let theirs = linked_song(&h.store, 1).await;
    let files = Arc::new(FakeLinked::default());
    h.jukebox.set_linked_files(files.clone());
    let admin = h.admin.clone();
    h.jukebox
        .add_request(&admin, theirs, &origin())
        .await
        .unwrap();
    h.jukebox
        .add_request(&admin, h.tracks[0], &origin())
        .await
        .unwrap();
    h.event(EngineEvent::NextNeeded { after: None }).await;
    assert_eq!(
        h.last_next(),
        Some(h.tracks[0]),
        "the song that's here goes first"
    );
    assert_eq!(
        *files.wanted.lock().unwrap(),
        [theirs],
        "theirs is fetched ahead"
    );

    // It arrives: it takes the next slot, the other waits its turn.
    files
        .files
        .lock()
        .unwrap()
        .insert(theirs, LinkedFile::Ready(PathBuf::from("/w/1.flac")));
    h.jukebox.linked_ready().await.unwrap();
    assert_eq!(h.last_next(), Some(theirs));
    let sent_path = h.sent.lock().unwrap().iter().rev().find_map(|c| match c {
        Command::SetNext(Some(t)) => Some(t.path.clone()),
        _ => None,
    });
    assert_eq!(sent_path, Some(PathBuf::from("/w/1.flac")));
    assert_eq!(h.play_next().await, theirs);
    assert_eq!(h.last_next(), Some(h.tracks[0]));

    // One that can't be fetched is dropped from the queue when its turn
    // comes.
    let lost = linked_song(&h.store, 2).await;
    files.files.lock().unwrap().insert(lost, LinkedFile::Failed);
    h.jukebox
        .add_request(&admin, lost, &origin())
        .await
        .unwrap();
    assert_eq!(h.play_next().await, h.tracks[0]);
    let queue = h.store.queue(djinn_store::MAIN_ROOM).await.unwrap();
    assert!(queue.iter().all(|q| q.track.id != lost), "{queue:?}");
}

/// Turns a party mode on for the harness's jukebox.
async fn mode_on(h: &mut Harness, mode: ModeSongs) -> Arc<RunningMode> {
    let running = Arc::new(RunningMode::default());
    running.set(Some(Arc::new(mode)));
    h.jukebox.set_running_mode(Arc::clone(&running));
    h.jukebox.mode_changed().await.unwrap();
    running
}

#[tokio::test]
async fn a_party_mode_keeps_banned_songs_out() {
    let mut h = Harness::new(6).await;
    let (banned, asked) = (h.tracks[7], h.tracks[8]);
    for id in [banned, asked] {
        h.jukebox.add_request(&h.user, id, &origin()).await.unwrap();
    }
    let mode = ModeSongs {
        name: "Halloween".into(),
        banned: h.tracks[..4].iter().copied().chain([banned]).collect(),
        ..ModeSongs::default()
    };
    mode_on(&mut h, mode).await;
    // The waiting request it bans is gone; the other plays next.
    let queue = h.store.queue(djinn_store::MAIN_ROOM).await.unwrap();
    assert_eq!(
        queue.iter().map(|q| q.track.id).collect::<Vec<_>>(),
        [asked]
    );
    assert_eq!(h.last_next(), Some(asked));
    assert!(matches!(
        h.jukebox.add_request(&h.user, banned, &origin()).await,
        Err(QueueError::NotAtThisParty)
    ));
    let admin = h.admin.clone();
    let added = h
        .jukebox
        .add_requests(&admin, &[banned, h.tracks[6]], &origin())
        .await
        .unwrap();
    assert_eq!(added, 1);

    // The playlist and wild play skip them too.
    let mut heard = Vec::new();
    for wild in [false, true] {
        if wild {
            h.jukebox.play_playlist(WILD_PLAY, None).await.unwrap();
            assert_eq!(h.jukebox.player_state().playlist.unwrap().name, "Halloween");
        }
        for _ in 0..12 {
            let id = h.play_next().await;
            h.finish(id).await;
            heard.push(id);
        }
    }
    assert!(!heard.contains(&banned));
    assert!(h.tracks[..4].iter().all(|id| !heard.contains(id)));
}

#[tokio::test]
async fn starting_a_mode_lets_the_song_playing_finish() {
    let mut h = Harness::new(6).await;
    h.jukebox.play_playlist(WILD_PLAY, None).await.unwrap();
    let playing = h.play_next().await;
    // Everything but one song is banned, the one playing too.
    let left = *h.tracks.iter().find(|id| **id != playing).unwrap();
    let mode = ModeSongs {
        banned: h.tracks.iter().copied().filter(|id| *id != left).collect(),
        ..ModeSongs::default()
    };
    h.sent.lock().unwrap().clear();
    let running = mode_on(&mut h, mode).await;
    h.jukebox.play_mode().await.unwrap();
    assert_eq!(h.last_next(), Some(left));
    assert!(!h
        .sent
        .lock()
        .unwrap()
        .iter()
        .any(|c| matches!(c, Command::Skip)));
    running.set(None);
    h.jukebox.mode_changed().await.unwrap();
    assert_eq!(h.jukebox.player_state().playlist.unwrap().name, "Wild play");
}

#[tokio::test]
async fn built_in_lists_play_as_the_auto_mix() {
    let mut h = Harness::new(3).await;
    h.jukebox.play_playlist(NEVER_PLAYED, None).await.unwrap();
    // Each song leaves the list as it plays, so none repeats.
    let mut heard = Vec::new();
    for _ in 0..h.tracks.len() {
        let id = h.play_next().await;
        h.finish(id).await;
        heard.push(id);
    }
    heard.sort_unstable();
    assert_eq!(heard, h.tracks);

    h.jukebox
        .play_playlist(RECENTLY_ADDED, Some(h.tracks[2]))
        .await
        .unwrap();
    assert_eq!(h.last_next(), Some(h.tracks[2]), "play from here");
}
