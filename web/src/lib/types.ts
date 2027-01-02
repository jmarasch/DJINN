// Mirrors the server's JSON.

export type Role = 'admin' | 'user' | 'guest'

export interface User {
  id: number
  username: string
  /** Set for guests; shown instead of username. */
  display_name: string | null
  role: Role
  /** Exempt from request limits. */
  unlimited: boolean
  mac: string | null
  created_at: number
  /** The account's role (see AccountRole); used when role is 'user'. */
  role_id: number
  status: AccountStatus
  /** Two-step sign-in is on. */
  two_step: boolean
  /** Only on the signed-in user (/me). */
  role_name?: string | null
  permissions?: Permissions
  /** DJINN GO asks this account for two-step sign-in. Only on /me. */
  two_step_required?: boolean
  /** The password came from the host's recovery command: change it now. Only on /me. */
  must_change_password?: boolean
}

/** Login's answer when the password was right but a code is needed. */
export interface NeedsCode {
  two_step: true
  ticket: string
}

export interface TwoStepStatus {
  on: boolean
  required: boolean
  recovery_codes_left: number
}

export interface TwoStepSetup {
  secret: string
  uri: string
  qr_svg: string
}

/** DJINN GO: a song's file links. */
export interface PlayLinks {
  url: string
  download_url: string | null
  /** The file's type, to check this device can play it. */
  mime: string
  /** Volume for even loudness, 1 for unchanged. */
  gain: number
  /** `url` plays an MP3 converted from the original. */
  converted: boolean
  /** Converting is on for this account (ask with convert). */
  can_convert: boolean
}

export interface ConvertSettings {
  enabled: boolean
  kbps: number
  jobs: number
  cache_mb: number
}

export interface GoPlaylist {
  id: number
  user_id: number
  owner: string
  name: string
  shared: boolean
  tracks: number
  /** It's yours, so you can change it. */
  mine: boolean
  updated_at: number
}

export interface PlaylistRow {
  entry_id: number
  /** Its entry is this one song. A song of an album or artist goes with the whole entry. */
  removable: boolean
  /** Where it is in the list of songs, if it can play. */
  song_index: number | null
  track_id: number | null
  title: string
  artist: string | null
  problem: 'not_in_library' | 'file_missing' | 'file_broken' | null
  error: string | null
}

export interface ShareTarget {
  id: number
  name: string
}

export interface GoPlaylistDetail extends GoPlaylist {
  songs: Track[]
  rows: PlaylistRow[]
}

/** Your DJINN GO preferences. */
export interface GoPrefs {
  /** What tapping a song does: play it now, play it next, or add it to the end. */
  tap: 'play' | 'queue' | 'end'
  /** How far radio wanders from where it started. */
  radio_wander: 'close' | 'some' | 'far'
}

export interface GoResume {
  queue: number[]
  position: number
  position_ms: number
  updated_at: number
  songs: Track[]
}

export interface GoHome {
  resume: GoResume | null
  recent: Track[]
  playlists: GoPlaylist[]
  newest: Track[]
}

export type LikeKind = 'track' | 'album' | 'artist'

export interface LikedIds {
  tracks: number[]
  albums: number[]
  artists: number[]
  /** Liked genres, as genre keys (`genreKey`). Older servers send none. */
  genres?: string[]
}

export interface LikedGenre {
  /** The genre key, lowercase with spaces. */
  genre: string
  /** The name as it was shown when it was liked. */
  name: string
}

export interface Liked {
  tracks: Track[]
  albums: Album[]
  artists: ArtistSummary[]
  genres?: LikedGenre[]
}

export type BlockKind = 'artist' | 'album' | 'genre' | 'track'

/** Something you asked DJINN GO never to play for you. */
export interface GoBlock {
  kind: BlockKind
  /** The artist's or album's id, or the genre key. */
  ref: string
  name: string
  at: number
}

export interface Played extends Track {
  played_at: number
}

export interface Submission {
  id: number
  user_id: number | null
  uploader: string | null
  file_name: string
  size: number
  title: string | null
  artist: string | null
  album: string | null
  duration_ms: number | null
  duplicate_of: number | null
  /** "Artist - Title" of the library song it looks like. */
  duplicate_title: string | null
  status: 'waiting' | 'approved' | 'declined'
  /** Why it was turned down. */
  note: string | null
  created_at: number
  decided_at: number | null
}

export interface UploadSettings {
  folder: string
  max_mb: number
}

export interface GoListener {
  username: string
  title: string
  seconds_ago: number
}

/** The Android app a server carries. */
export interface GoAppRelease {
  version: string
  version_code: number
  sha256: string
  size: number
}

export interface GoKeepRules {
  sign_out: 'delete' | 'keep'
  away: 'lock' | 'delete' | 'off'
  away_days: number
}

export interface GoStatus {
  android_app: (GoAppRelease & { url: string; qr_svg: string }) | null
  encryption: boolean
  security_code: string | null
  keep: GoKeepRules
  server_name: string
  default_name: string
  discoverable: boolean
  enabled: boolean
  allow_remote: boolean
  allow_plain_remote: boolean
  https_hostname: string
  upnp: boolean
  upnp_error: string | null
  upnp_external_ip: string | null
  upnp_verified: boolean
  running: boolean
  error: string | null
  port: number
  addresses: string[]
  tailscale: string | null
  trusted_proxies: string
  admin_two_step: boolean
  listening: GoListener[]
  mbps: number
}

export interface SignIn {
  id: number
  at: number
  user_id: number | null
  username: string
  ip: string | null
  user_agent: string | null
  via: 'party' | 'go'
  outcome: string
}

export type AccountStatus = 'active' | 'pending' | 'disabled'

/** What an account may do. */
export interface Permissions {
  go: boolean
  go_remote: boolean
  /** 0 is no limit. */
  max_streams: number
  downloads: boolean
  share_playlists: boolean
  submit_music: boolean
  submit_without_review: boolean
  unlimited_requests: boolean
  /** Must use two-step sign-in for DJINN GO. */
  require_two_step: boolean
  /** May have songs converted, when converting is on. */
  convert: boolean
  /** May start a playlist as what plays when the requests run out. */
  auto_mix: boolean
}

export interface AccountRole extends Permissions {
  id: number
  name: string
  /** Listener: editable, never deleted. */
  builtin: boolean
  accounts: number
}

export type SignupMode = 'closed' | 'review' | 'open'

export interface SignupSettings {
  mode: SignupMode
  role_id: number
}

export interface Invite {
  id: number
  role_id: number
  role_name: string
  note: string
  /** null: no limit. */
  uses_left: number | null
  used: number
  created_at: number
  /** null: never. */
  expires_at: number | null
}

/** A signed-in device. */
export interface Device {
  id: number
  created_at: number
  last_seen_at: number
  expires_at: number
  ip: string | null
  user_agent: string | null
  /** The device asking. */
  current: boolean
}

export interface Mode {
  guest_mode: boolean
  setup_needed: boolean
  /** Name this device used last time, if recognized. */
  welcome_back: string | null
  /** Whether people can create their own accounts. */
  signup: SignupMode
}

export interface GuestSummary {
  id: number
  name: string
  mac: string | null
  names: string
  last_ip: string | null
  first_seen: number
  last_seen: number
  requests: number
  unlimited: boolean
}

export interface RequestLogEntry {
  at: number
  track_id: number
  title: string | null
  artist: string | null
  user_id: number | null
  name: string | null
  mac: string | null
  ip: string | null
}

export interface Credit {
  id: number
  name: string
  featured: boolean
}

export interface Track {
  id: number
  title: string
  /** The credit as tagged, like "Zara Larsson & David Guetta". */
  artist: string | null
  /** Each credited artist, in order. */
  credits: Credit[]
  album: string | null
  album_artist: string | null
  artist_id: number | null
  album_id: number | null
  track_no: number | null
  disc_no: number | null
  year: number | null
  genre: string | null
  duration_ms: number | null
  art_hash: string | null
  /** A genre or two, in the library's song list. */
  genres?: string[]
  /** In the library lists: plays, party and GO, skipped or not. */
  plays?: number
  /** In the library lists: how many people favorited it. */
  likes?: number
  /** Lyrics found: 0 none (or not looked for yet), 1 words, 2 timed. */
  lyrics?: number
  /** 0 not AI, 1 the words were made by an AI, 2 a person's words timed by an AI. */
  lyrics_ai?: number
  lyrics_failed?: number
  /** 1 for an instrumental: no words to sing. */
  instrumental?: number
}

export type LyricsFilter = 'all' | 'words' | 'timed'

/** Finding lyrics, for the Library tab's progress box. */
export interface LyricsProgress {
  running: boolean
  phase: '' | 'reading' | 'looking up'
  held: Held | null
  songs: number
  words: number
  timed: number
  unread: number
  to_ask: number
}

export interface Album {
  id: number
  title: string
  artist_id: number
  artist: string
  year: number | null
  art_hash: string | null
  /** Comma separated, from MusicBrainz. */
  genres: string | null
  /** Its folder's name, when another album has the same name and artist. */
  label: string | null
  /** In the library lists: plays, party and GO, skipped or not. */
  plays?: number
  /** In the library lists: how many people favorited it. */
  likes?: number
  /** In the album list: how many songs it has. */
  songs?: number
  /** On the artist page: when its newest song was added (ms). */
  added?: number | null
  /** On the artist page: the year it first came out, from MusicBrainz
   * (the tags often give a reissue's year). */
  first_year?: number | null
}

export interface Artist {
  id: number
  name: string
  art_hash: string | null
}

export interface SearchResults {
  tracks: Track[]
  albums: Album[]
  artists: Artist[]
  /** The query read as a description ("80's hair metal"), if it is one. */
  described: Described | null
  /** The AI reader might understand the query better (see api.ask). */
  ask: boolean
  /** Songs whose lyrics have the words typed (two or more words). */
  lyrics?: LyricHit[]
  /** The party mode that's on hid something that matched. */
  hidden?: boolean
}

export interface Described {
  /** What was understood, like ["1980s", "hair metal"]. */
  summary: string[]
  /** Words that weren't understood. */
  unknown: string[]
  tracks: Track[]
  /** Songs that fit in all (more than shown). */
  total: number
  artists: ArtistSummary[]
  /** The AI reader read the query. */
  read_by_ai: boolean
}

export interface AlbumDetail extends Album {
  tracks: Track[]
}

export interface TopTrack extends Track {
  requests: number
  plays: number
}

export interface ArtistDetail extends Artist {
  bio: string | null
  bio_url: string | null
  genres: string | null
  /** Credit for a free-licensed photo. */
  photo_credit: string | null
  photo_credit_url: string | null
  top_tracks: TopTrack[]
  albums: Album[]
  /** Other artists' albums this artist is credited on. */
  appears_on: Album[]
  other_tracks: Track[]
}

export interface QueueItem {
  id: number
  user_id: number
  username: string
  added_at: number
  /** Others who asked for it too, in order. */
  backers: Backer[]
  track: Track
}

export interface Backer {
  user_id: number
  name: string
}

export type PlaySource = 'request' | 'pool'

export interface Entry {
  track: Track
  source: PlaySource
  requested_by: string | null
  requested_by_id: number | null
  /** Others who asked for it too. */
  backers: string[]
}

export interface NowPlaying {
  current: Entry | null
  position_ms: number
  up_next: Entry | null
  /** The auto mix's songs planned after that, in order. */
  later?: Entry[]
}

export type PlayState = 'idle' | 'playing' | 'paused'

export interface PlaylistRef {
  id: number
  name: string
  shuffle: boolean
}

export interface PlayerState {
  state: PlayState
  volume: number
  /** Seconds; 0 joins songs gaplessly. */
  crossfade_secs: number
  /** Plays when nobody has requested anything. */
  playlist: PlaylistRef | null
  /** Votes to skip the song playing. */
  skip_votes: number
  /** Who voted. */
  skip_voters: number[]
  /** Votes that skip it; 0 when skip voting is off. */
  skip_votes_needed: number
  /** Voted to skip the last song, so sit this one out. */
  skip_resting: number[]
}

/** The mood dial: everyone nudges the auto mix from chill (-1) to hype (1). */
export interface MoodState {
  /** In use (Admin > Smart Play). */
  on: boolean
  /** Where it is now. */
  value: number
  /** Where it rests without anyone's setting (the party schedule's). */
  base: number
  /** Each person's setting, by user id. */
  votes: Record<string, number>
  /** Songs have been listened to (sound analysis), so it has something to go by. */
  works: boolean
}

/** One party schedule rule: from when to when, and what to set as it starts. */
export interface ScheduleRule {
  /** 0 Monday to 6 Sunday; empty for every day. */
  days: number[]
  /** Minutes after midnight. */
  from: number
  until: number
  play: { kind: 'keep' | 'wild' | 'recent' | 'unplayed' } | { kind: 'playlist' | 'mode'; id: number }
  mood: number | null
  volume: number | null
}

export interface PartySchedule {
  on: boolean
  rules: ScheduleRule[]
  /** The rule holding now. */
  holding?: number | null
}

export interface OutputStatus {
  /** The devices playing, joined. */
  device: string | null
  sample_rate: number | null
  /** Why nothing plays, when no output does. */
  error: string | null
  outputs: LiveOutput[]
}

export interface LiveOutput {
  id: number
  state: 'disabled' | 'waiting' | 'playing'
  device: string | null
  sample_rate: number | null
  error: string | null
  /** The output the others are kept in time with. */
  clock: boolean
  drift_ppm: number
  offset_ms: number
}

export interface OutputConfig {
  id: number
  /** Empty for the system default device. */
  device_id: string
  label: string
  enabled: boolean
  volume_trim: number
  delay_ms: number
  /** The room its speakers play. */
  room_id: number
}

export interface OutputList {
  outputs: OutputConfig[]
  status: OutputStatus
  max_delay_ms: number
}

export interface AudioDevice {
  id: string
  name: string
  is_default: boolean
  added: boolean
}

/** The steps of a library check, in order. */
export type ScanPhase = 'finding' | 'reading' | 'sorting' | 'done'

export interface ScanProgress {
  phase: ScanPhase
  found: number
  to_read: number
  read: number
  removed: number
  done: boolean
}

export type EntryKind = 'track' | 'album' | 'artist'

export interface PlaylistSummary {
  id: number
  owner_id: number
  owner: string
  name: string
  shuffle: boolean
  /** Everyone can see and play it. */
  shared: boolean
  entry_count: number
  /** Songs it covers that can play. */
  song_count: number
  created_at: number
  updated_at: number
}

export interface PlaylistListItem extends PlaylistSummary {
  active: boolean
  problem_songs: number
}

export interface ImportedPlaylist {
  id: number
  name: string
  found: number
  missing: number
}

export interface ImportResult {
  playlists: ImportedPlaylist[]
  skipped: number
}

export interface PlaylistCheck {
  playlist_id: number
  running: boolean
  done: number
  total: number
  problems: number
}

export interface UnplayableSong {
  track_id: number
  title: string
  artist: string | null
  album: string | null
  removed: boolean
  error: string | null
}

export interface PlaylistEntry {
  id: number
  kind: EntryKind | 'wanted'
  ref_id: number
  name: string | null
  subtitle: string | null
  art_hash: string | null
  position: number
  problem_songs: number
}

export interface PlaylistDetail extends PlaylistSummary {
  entries: PlaylistEntry[]
  tracks: Track[]
  unplayable: UnplayableSong[]
}

export interface LibraryRoot {
  path: string
  from_config: boolean
  available: boolean
}

export interface Folder {
  name: string
  path: string
}

export interface FolderListing {
  path: string | null
  parent: string | null
  dirs: Folder[]
  places: Folder[]
}

export interface Settings {
  history_window: number
  /** A copy of a song that played recently counts as played. */
  avoid_copies: boolean
  search_history: boolean
  /** How long search boxes wait after typing; 0 only on Enter. */
  search_wait_ms: number
  wishlist_everyone: boolean
  per_user_limit: number
  /** 0 means no cap. */
  max_queue: number
  guest_mode: boolean
  online_artist_info: boolean
  /** Sent to MusicBrainz, which needs one. */
  musicbrainz_contact: string
  /** Album covers, genres and exact artist matches from MusicBrainz. */
  musicbrainz: boolean
  /** Analyze every song's sound after library checks. */
  sound_analysis: boolean
  /** Slideshows of more artist pictures (Wikimedia Commons). */
  artist_pictures: boolean
  picture_settings: PictureSettings
  /** When sound analysis and AI listening may run. */
  background: Schedule
  /** Artist names never split, one per line. */
  artist_keep_whole: string
  /** Show artists who appear only as a secondary song credit. */
  show_collaboration_artists: boolean
  /** A file's original release date wins over its own (reissue) date. */
  original_years: boolean
  /** Albums with one name stay apart when their folders hold different releases. */
  album_folders: boolean
  /** Songs and artists a genre page loads at a time. */
  genre_page_size: number
  /** Hours before a genre's shuffled order is made again; 0 for every visit. */
  genre_refresh_hours: number
  discover_refresh_minutes: number
  /** How much of a song a play must hear to count in the library lists, in percent. */
  play_count_percent: number
  /** The TV page (/tv) works without signing in. */
  tv_page: boolean
  /** The TV page can play the party without signing in. */
  tv_sound: boolean
  /** Anyone signed in can play the party in their own browser. */
  play_here: boolean
  /** Votes that skip a song; 0 turns skip voting off. */
  skip_votes: number
  /** AcoustID application key, for identifying songs by sound. */
  acoustid_key: string
}

export interface PictureSettings {
  count: number
  /** 0 means no separate per-artist size limit. */
  per_artist_mb: number
  /** 0 means no cache limit. */
  cache_mb: number
  max_edge: number
  min_width: number
  min_height: number
  deezer: boolean
  wikipedia: boolean
  commons: boolean
  fanart: boolean
  fanart_key: string
  audiodb: boolean
  audiodb_key: string
  unsplash: boolean
  unsplash_key: string
  allow_remote: boolean
}

export interface ArtCacheStatus {
  used_bytes: number
  max_bytes: number
}

export interface UnsplashChoice {
  id: string
  thumbnail: string
  credit: string
  credit_url: string
  width: number
  height: number
}

export interface Page<T> {
  items: T[]
  total: number
}

export interface ArtistSummary {
  id: number
  name: string
  art_hash: string | null
  track_count: number
  /** In the library lists: the start of their bio. */
  about?: string
  /** In the library lists: comma separated. */
  genres?: string
  /** In the library lists: plays, party and GO, skipped or not. */
  plays?: number
  /** In the library lists: how many people favorited it. */
  likes?: number
  /** In the artist list: how many albums they have. */
  albums?: number
}

/** Year is newest first, oldest is by year oldest first. */
export type TrackSort = 'title' | 'artist' | 'added' | 'popular' | 'year' | 'oldest'

export type ArtistSort = 'name' | 'added'
/** Year is newest first, oldest is by year oldest first. */
export type AlbumSort = 'name' | 'year' | 'oldest' | 'added'
export type AlbumFilter = 'all' | 'various' | 'soundtracks'

/** Where a letter or year starts in a sorted list. */
export interface Jump {
  label: string
  offset: number
}

export interface LookupSummary {
  checked: number
  photos: number
  bios: number
  covers: number
  genres: number
}

export interface LookupStatus {
  running: boolean
  last: LookupSummary | null
  finished_at: number | null
}

/** What asking for background work did. */
export interface StartResponse {
  status: 'started' | 'running' | 'queued'
}

export type ReplayGainMode = 'off' | 'track' | 'album'

/** AI listening, for the library's progress bar. */
export interface Listening {
  /** Switched on with the model installed. */
  on: boolean
  running: boolean
  heard: number
  waiting: number
  held: Held | null
}

/** When heavy background work may run; hours are this computer's time. */
export interface Schedule {
  when: 'any' | 'idle' | 'hours'
  from: number
  until: number
}

/** Why background work is waiting. */
export type Held = { reason: 'music' } | { reason: 'hours'; from: number; until: number }

export type ProblemKind =
  | 'missing_folder'
  | 'unreadable'
  | 'bad_name'
  | 'unsupported'
  | 'tags'
  | 'wont_play'
  | 'reported'
  | 'reported_lyrics'
  | 'no_artist'
  | 'no_album'
  | 'album_no_cover'
  | 'album_no_year'
  | 'album_no_genre'
  | 'duplicate_albums'
  | 'identical_files'
  | 'duplicates'
  | 'bogus_values'
  | 'odd_length'
  | 'low_bitrate'
  | 'title_junk'
  | 'name_mismatch'
  | 'artist_variants'
  | 'split_across_artists'
  | 'cover_differs'
  | 'track_gaps'
  | 'no_lyrics'
  | 'no_loudness'
  | 'vanished'
  | 'ai_lyrics'
  | 'junk_lyrics'
  | 'no_length_header'
  | 'messy_genres'
  | 'wrong_lyrics'
  | 'odd_lyrics'

/** A genre and how many songs have it (Admin > Genres > Containers). */
export interface GenreCountRow {
  genre: string
  songs: number
  /** Placed by hand: Auto-group leaves it where it is. */
  pinned: boolean
}

/** Genre containers: similar genres shown under one name. */
/** One genre of DJINN's genre web (Admin > Genres > Family tree). */
export interface WebGenre {
  name: string
  aliases: string[]
  /** Places in the list. */
  parent: number | null
  depth: number
  from_year: number | null
  until_year: number | null
  /** What it grew out of besides its parent. */
  from: number[]
  /** Genres it's close to or crosses over with. */
  near: number[]
  /** What it was a reaction against. */
  against: number[]
  /** Songs in the library that land here. */
  songs: number
  /** Songs that land here or below it, each counted once. */
  songs_below: number
}

export interface WebTree {
  genres: WebGenre[]
  /** The library's genres the web doesn't know yet, with their songs. */
  unplaced: [string, number][]
}

export interface GenreGroups {
  enabled: boolean
  containers: { id: number; name: string; auto: boolean; genres: GenreCountRow[] }[]
  /** Genres in no container. */
  loose: GenreCountRow[]
}

/** A way Auto-group can sort the genres. */
export interface GenreGroupChoice {
  containers: number
  grouped: number
  step: number
}

/** The thorough check of MP3 length headers. */
export interface Mp3Check {
  running: boolean
  /** MP3s checked as they are now, of `total`. */
  checked: number
  total: number
  missing: number
}

/** How the lyrics cleanup is going (junk taken out of files). */
export interface LyricsClean {
  running: boolean
  total: number
  done: number
  /** Files whose lyrics were cleaned. */
  cleaned: number
  failed: number
  /** Songs in folders DJINN may not change, left alone. */
  view_only: number
  finished_at: number | null
  /** The editor history batch that undoes the run. */
  batch: number | null
}

/** What to do with lyrics tags: take them out, put .lrc files in, or both. */
export type LyricsTagsWhat = 'strip' | 'fill' | 'match'

export interface LyricsTagsAsk {
  what: LyricsTagsWhat
  preview: boolean
  /** Save lyrics only a tag has as a .lrc before the tag goes. */
  keep: boolean
  right_only: boolean
  /** Only songs in this folder; empty for all. */
  folder: string
}

export interface LyricsFiles {
  running: boolean
  what: 'report' | LyricsTagsWhat | null
  /** It only looked; nothing was written. */
  preview: boolean
  total: number
  done: number
  tags_out: number
  tags_in: number
  lrc_saved: number
  lrc_out: number
  database: number
  same: number
  left_wrong: number
  left_unchecked: number
  view_only: number
  failed: number
  rows: {
    track_id: number
    title: string
    artist: string | null
    file: string
    start: string
    by_hand: boolean
    tag: boolean
    lrc: boolean
    database: boolean
    view_only: boolean
  }[]
  report: { made_at: number; wrong: number; right: number; not_here: number; changed: number } | null
  stopped: boolean
  error: string | null
  finished_at: number | null
  batch: number | null
}

export interface ProblemCount {
  kind: ProblemKind
  count: number
  /** Not added, or added but broken, rather than a gap in the tags. */
  trouble: boolean
  /** Rows are albums. */
  per_album: boolean
  hidden: boolean
  /** Its songs can be quarantined (moved or copied to another library folder). */
  songs: boolean
  /** Left out because the admin said they're fine as they are. */
  fine: number
}

export interface ProblemSummary {
  kinds: ProblemCount[]
  /** Trouble the admin hasn't hidden. */
  trouble: number
}

export interface ProblemItem {
  path: string | null
  detail: string
  track_id: number | null
  album_id: number | null
  title: string | null
  artist: string | null
  album: string | null
  noticed_at: number | null
  /** The other album or song of a pair (of a copy, the one to keep). */
  other_id: number | null
  /** An album's different covers are one picture saved more than once. */
  same_picture: boolean
  /** What "this is fine" keeps it under. */
  key: string
}

/** A song of a problem, with what its file is. */
export interface ProblemSong extends EditorSong {
  size: number
  codec: string | null
  /** The cover its file or folder gave it. */
  own_art: string | null
  /** The genre tag as written, not the genre DJINN chose. */
  tag_genre: string | null
  embedded: string | null
}

/** One of the covers an album's songs show. */
export interface ProblemCover {
  hash: string
  width: number | null
  height: number | null
  bytes: number | null
  songs: number[]
  in_files: number
  folder_files: string[]
  same_as_first: boolean
}

/** One problem up close. */
export interface ProblemLook {
  songs: ProblemSong[]
  /** More songs than are shown. */
  more: boolean
  covers: ProblemCover[]
  gaps: { disc: number; missing: number[]; repeated: number[] }[]
}

/** What the listener made of a song's lyrics. */
export interface LyricsCheck {
  verdict: 'right' | 'unsure' | 'wrong' | 'no_singing' | null
  reviewed: 'right' | 'wrong' | null
  status: 'new' | 'working' | 'done' | 'failed'
  error: string | null
  heard: string | null
  shared_pct: number | null
  sure_pct: number | null
}

/** Checking lyrics by listening (Admin > AI > Lyrics). */
export interface LyricsVerify {
  on: boolean
  /** Every song, not only the ones that look odd. */
  all: boolean
  /** How much of each song is listened to, in percent. */
  part: number
  /** There's a listener to do it. */
  ready: boolean
  /** The listener here can't separate vocals, which checking needs. */
  needs_vocals: boolean
  running: boolean
  held: Held | null
  counts: {
    total: number
    right: number
    wrong: number
    no_singing: number
    unsure: number
    failed: number
    odd: number
    waiting: number
  }
  secs_per_song: number | null
  now: { track_id: number; title: string; artist: string | null }[]
  signs: { sign: string; waiting: number; checked: number; wrong: number; chance: number }[]
}

export type DuplicateReason = 'name' | 'recording' | 'sound'

export interface DuplicateCopy {
  id: number
  title: string
  artist: string | null
  album: string | null
  album_id: number | null
  path: string
  format: string | null
  sample_rate: number | null
  kbps: number | null
  duration_ms: number | null
  /** The copy DJINN suggests keeping. */
  keep: boolean
}

export interface DuplicateGroup {
  reasons: DuplicateReason[]
  songs: DuplicateCopy[]
}

export interface DuplicateListing {
  total: number
  songs: number
  groups: DuplicateGroup[]
  /** Copies in other folders or at another track are listed too. */
  across_albums: boolean
  sound_analysis: boolean
}

export interface CheckSummary {
  at: number
  added: number
  removed: number
  trouble: number
  trouble_change: number
  duplicates: number
  duplicates_change: number
  reports: number
  reports_change: number
}

export interface ScheduledCheck {
  on: boolean
  /** 0 to 23, the DJINN computer's time. */
  hour: number
  last: CheckSummary | null
}

export interface Wish {
  id: number
  artist: string
  title: string
  status: 'open' | 'got' | 'ignored'
  track_id: number | null
  askers: number
  created_at: number
  updated_at: number
}

export interface SearchCount {
  query: string
  searches: number
  people: number
  results: number
  requested: number
  last_at: number
}

export interface SearchHistory {
  on: boolean
  searches: SearchCount[]
}

export interface StatsFilter {
  from?: number | null
  until?: number | null
  user?: number | null
  party: boolean
  go: boolean
}

export interface StatSong {
  track_id: number
  title: string
  artist: string | null
  album_id: number | null
  plays: number
  skips: number
  listened_ms: number
}

export interface Stats {
  from: number | null
  summary: {
    plays: number
    listened_ms: number
    skips: number
    songs: number
    requests: number
    requesters: number
  }
  top_songs: StatSong[]
  top_artists: { artist_id: number; name: string; plays: number; skips: number }[]
  top_requested: { track_id: number; title: string | null; artist: string | null; requests: number }[]
  top_requesters: { user_id: number | null; name: string | null; requests: number }[]
  most_skipped: StatSong[]
  by_hour: [number, number][]
  by_weekday: [number, number][]
  by_day: [string, number][]
}

export interface HistoryCounts {
  party_plays: number
  go_plays: number
  requests: number
}

export interface GoYear {
  year: number
  years: number[]
  plays: number
  minutes: number
  songs: number
  skips: number
  requests: number
  top_songs: StatSong[]
  top_artists: { artist_id: number; name: string; plays: number; skips: number }[]
  months: number[]
  busiest_month: number | null
  first: Track | null
}

export interface LibraryStatus {
  scanning: boolean
  last_scan: ScanProgress | null
  tracks: number
  art_dir: string
  /** Sound analysis, then AI listening; artist lookups alongside. */
  analysis: LoudnessStatus
  listening: Listening
  lookup_running: boolean
  lyrics: LyricsProgress
}

export interface LoudnessStatus {
  /** Songs whose loudness is known (tags or measured). */
  known: number
  /** Songs still to analyze. */
  waiting: number
  /** Songs analyzed (loudness and sound). */
  analyzed: number
  /** Analyzed songs with no loudness: silent, or files that won't play. */
  unmeasured: number
  running: boolean
  /** Sound analysis is switched on. */
  on: boolean
  held: Held | null
}

export interface ReplayGainSettings {
  mode: ReplayGainMode
  preamp_db: number
  max_preamp_db: number
  loudness: LoudnessStatus
}

export interface EqualizerSettings {
  enabled: boolean
  /** Twelve frequency bands in dB, from 32 Hz to 16 kHz. */
  bands_db: number[]
  output_gain_db: number
  /** Lower the output by the biggest band boost so the EQ never adds level. */
  auto_headroom: boolean
}

export interface CastDevice {
  id: string
  name: string
  kind: 'cast' | 'dlna' | 'sonos'
  model: string | null
  /** A Google Cast speaker group (plays in sync on every speaker in it). */
  group: boolean
  /** Has a screen, so it can show the TV page. */
  screen: boolean
  /** DJINN is casting to it, or trying to. */
  active: boolean
  /** Showing the TV page (with sound), not just audio. */
  page: boolean
  playing: boolean
  buffering: boolean
  volume: number | null
  /** The device sets its own volume (a TV remote). */
  volume_fixed: boolean
  error: string | null
  /** The room it plays; Main until it's put in another. */
  room_id: number
  /** Someone put it in a room. */
  placed: boolean
}

export interface CastList {
  devices: CastDevice[]
  listeners: number
}

export interface AiStatus {
  installed: boolean
  enabled: boolean
  /** Loaded and ready. */
  ready: boolean
  /** Bytes. */
  download_size: number
  /** [done, total] bytes while downloading. */
  downloading: [number, number] | null
  error: string | null
  heard: number
  waiting: number
  listening: boolean
  held: Held | null
  reader: ReaderStatus
  options: AiOptions
  system: SystemInfo
}

export interface AiOptions {
  listen_speed: 'gentle' | 'normal' | 'fast'
  /** Songs with no genres get the ones the AI hears. */
  genre_tags: boolean
  /** Whose searches the AI reader reads. */
  reader_for: 'everyone' | 'users' | 'admins'
  /** Minutes with no searches before the reader rests; 0 never. */
  reader_rest_minutes: number
}

/** What this computer has. */
export interface SystemInfo {
  cores: number
  /** Bytes; null where DJINN can't tell. */
  memory_total: number | null
  memory_available: number | null
}

/** Where a radio starts from. */
export type RadioSeed = { kind: 'track'; id: number } | { kind: 'artist'; id: number } | { kind: 'genre'; name: string }

/** A song's genres (tags, album, artists) and styles (AI listening). */
export interface TrackTags {
  genres: string[]
  styles: string[]
}

export interface GenrePage {
  name: string
  total: number
  artist_total: number
  tracks: Track[]
  artists: ArtistSummary[]
  /** Genres linked to it on the genre cloud, strongest first (0 to 1). */
  related: { name: string; songs: number; strength: number }[]
}

/** Every genre in the library and how they relate (Library > Genres). */
export interface GenreMap {
  /** By name, with how many songs have each. */
  genres: { name: string; songs: number }[]
  /** Related genres, as indexes into `genres`; strength 0 to 1. */
  links: { a: number; b: number; strength: number }[]
  /** Links among the biggest genres only, for the cloud's top level. */
  top_links: { a: number; b: number; strength: number }[]
}

/** Version and updates (Admin > About). */
export interface About {
  version: string
  commit: string
  commit_date: string
  /** A test build's label (commit, edits, time); empty for releases. */
  build_label: string
  repository: string
  contact: string
  check_updates: boolean
  auto_update: boolean
  /** Takes nightly builds as well as stable releases. */
  nightly: boolean
  /** This copy is a nightly build. */
  nightly_build: boolean
  /** This copy is a test build made on a developer's computer. */
  local_build: boolean
  /** The latest release on the channel can be installed again over this copy. */
  can_reinstall: boolean
  /** Unix ms of the last check. */
  checked_at: number | null
  latest: Release | null
  update_available: boolean
  /** Why the update can't be installed from here. */
  cannot_install: string | null
  error: string | null
  installing: boolean
  /** [done, total] bytes while downloading an update. */
  progress: [number, number] | null
}

export interface Release {
  version: string
  url: string
  notes: string
  published_at: string | null
}

/** The AI reader for free-form search requests. */
export interface ReaderStatus {
  installed: boolean
  enabled: boolean
  ready: boolean
  download_size: number
  downloading: [number, number] | null
  error: string | null
  /** Built to use a GPU when there is one. */
  gpu_build: boolean
  /** Loaded onto a GPU. */
  on_gpu: boolean
  /** An NVIDIA graphics driver is installed, so the GPU pack can help. */
  nvidia: boolean
  gpu_installed: boolean
  /** Use the graphics card when the pack is installed. */
  gpu_enabled: boolean
  /** Rough download size of the pack, in bytes. */
  gpu_pack_size: number
  gpu_downloading: [number, number] | null
  gpu_error: string | null
  /** Why the reader runs on the processor although it could use the graphics card. */
  gpu_note: string | null
  /** Resting after going unused; loads again with the next search. */
  resting: boolean
}

export interface IdentifyStatus {
  /** Songs missing something, not checked yet. */
  waiting: number
  /** Found, waiting for review. */
  found: number
  applied: number
  running: boolean
  needs_key: boolean
  needs_contact: boolean
}

export interface IdentificationRow {
  track_id: number
  score: number | null
  title: string | null
  artist: string | null
  album: string | null
  year: number | null
  genres: string | null
  current_title: string
  current_artist: string | null
  current_album: string | null
  current_year: number | null
}

/** Smart Play's switches (Admin > Smart Play). */
/** How each person's own taste weighs DJINN GO's wild play and radio. */
export interface GoTaste {
  /** Percent, 0 to 200. */
  strength: number
  skips: boolean
  /** 0 never fades. */
  fade_days: number
  /** The most a song can be lifted, times. */
  most: number
  /** The least, as one in this many. */
  least: number
  /** Percent of taste radio uses. */
  radio: number
}

export interface SmartPlaySettings {
  smart_play: boolean
  smart_playlists: boolean
  /** How much what parties did counts, 0 to 100. */
  strength: number
}

/** The party mode that isn't one: what's learned while none is on. */
export const EVERYDAY = 1

/** A party mode: what it leans into and bans, and what its parties liked. */
export interface PartyStyle {
  id: number
  name: string
  requests: number
  plays: number
  created_at: number
  /** Percent of its own mix that comes from what it leans into. */
  lean_share: number
  /** How many things it leans into and bans. */
  leans: number
  bans: number
}

/** The mode that's on; both null when none is. */
export interface PartyModeOn {
  id: number | null
  name: string | null
}

export type ModeKind = 'artist' | 'genre' | 'track'

/** One thing a mode leans into, or bans. */
export interface ModeRule {
  kind: ModeKind
  /** An artist's or song's id, or a genre's name. */
  ref: string
  lean: boolean
}

export interface NamedModeRule extends ModeRule {
  name: string
  artist: string | null
}

export interface ModeDetail {
  mode: PartyStyle
  rules: NamedModeRule[]
  /** How many songs the preview shows. */
  preview: number
}

/** What matched, to add to a mode. */
export interface ModeFound {
  genres: { name: string; songs: number }[]
  artists: Artist[]
  tracks: Track[]
}

export interface GenreKind {
  name: string
  /** How far below the genre asked about. */
  depth: number
  songs: number
}

export interface GenreKinds {
  name: string
  songs: number
  kinds: GenreKind[]
  near: GenreKind[]
}

export interface ModePreviewSong extends Track {
  genres: string[]
  leaned: boolean
}

/** A sample of what a mode would play. */
export interface ModePreview {
  count: number
  songs: ModePreviewSong[]
  library: number
  banned: number
  leaned: number
}

/** The playlists that keep themselves. */
export type BuiltIn = 'recently_added' | 'never_played'

export interface BuiltInListItem {
  list: BuiltIn
  /** Its id as the playing playlist. */
  id: number
  songs: number
  active: boolean
}

export interface BuiltInSongs {
  total: number
  tracks: Track[]
}

export interface SmartPlay extends SmartPlaySettings {
  /** The mode that's on. */
  active: number | null
  styles: PartyStyle[]
  /** The mood dial's switches. */
  mood: { on: boolean; strength: number }
}

/** The most favored and most avoided, strongest first. */
export interface Extremes<T> {
  favored: T[]
  avoided: T[]
}

export interface LearnedSong {
  track: Track
  /** Above 1 favored, below 1 avoided. */
  weight: number
  requests: number
  finished: number
  skipped: number
}

export interface Learned {
  songs: Extremes<LearnedSong>
  artists: Extremes<{ artist: ArtistSummary; weight: number }>
  genres: Extremes<{ name: string; weight: number }>
}

/** Tags DJINN can correct; the music files aren't changed. */
export type TagField = 'title' | 'artist' | 'album' | 'album_artist' | 'year' | 'genre'

/** A song's corrections; null keeps the file's value. */
export type TagEdit = { [F in TagField]: F extends 'year' ? number | null : string | null }

export interface TrackEdit {
  track: Track
  edited: TagEdit
}

/** Changed fields: one left out stays, null goes back to the file's. */
export type TagFields = { [F in TagField]?: string | number | null }

/** Corrections for songs. */
export type TagChange = { track_ids: number[] } & TagFields

/** A backup waiting to be restored. */
export interface UploadedBackup {
  /** The DJINN that made it. */
  version: string
  created_ms: number
  /** Its music folders; `here` when the same folder exists on this computer. */
  folders: { from: string; here: boolean }[]
}

/** Admin > System: how DJINN is doing. */
export interface SystemStatus {
  version: string
  started_ms: number | null
  /** Where phones reach DJINN. */
  addresses: string[]
  /** Windows has the network set to Public, which blocks phones. */
  public_network: boolean
  songs: number
  artists: number
  albums: number
  /** The music files' size together. */
  library_bytes: number
  /** How long the songs last together, in ms. */
  library_ms: number
  library_folders: number
  scanning: boolean
  last_scan: { found: number; to_read: number; read: number; removed: number; done: boolean } | null
  state: PlayState
  outputs: OutputStatus
  casts: { name: string; playing: boolean; error: string | null }[]
  ai_listening: boolean
  ai_reader: boolean
  data_dir: string | null
  database_bytes: number
  art_bytes: number
  models_bytes: number
  log_file: string | null
  /** How busy the processor is, 0 to 1. */
  cpu: number | null
  memory_total: number | null
  memory_available: number | null
  /** The disk holding DJINN's data. */
  disk_total: number | null
  disk_available: number | null
  /** When a backup was last downloaded. */
  last_backup_ms: number | null
}

export interface ServerPorts {
  party_port: number
  go_port: number
  pending_party_port: number
  pending_go_port: number
}

export interface LogSettings {
  level: 'trace' | 'warn' | 'error'
  keep_days: number
  /** When full tracing goes back to warnings and errors (ms since 1970). */
  trace_until?: number | null
}

export interface SaveLogSettings {
  level: 'trace' | 'warn' | 'error'
  keep_days: number
  /** How long full tracing runs for; left out keeps the time it ends. */
  trace_minutes?: number
}

/** What Admin > System can clear out. */
export type SystemReset = 'queue' | 'tag_edits' | 'imported_lyrics' | 'analysis' | 'listening' | 'history' | 'settings' | 'everything'

/** A picture of an artist for slideshows. */
export interface ArtistPicture {
  art_hash: string
  /** "Author (License)". */
  credit: string
  /** Its page on Wikimedia Commons. */
  credit_url: string
  source: 'commons' | 'manual' | 'fanart' | 'audiodb' | 'unsplash'
  remote_url: string | null
}

/** A timed line of lyrics. */
export interface LyricLine {
  ms: number
  text: string
}

/** A song's lyrics: timed lines when there are some, otherwise plain words. */
export interface Lyrics {
  lines: LyricLine[] | null
  plain: string | null
  instrumental: boolean
  /** lrc (a file beside the song), file (its tags), lrclib (online) or bulk (imported). */
  source: string
  /** 'made': an AI wrote the words by listening (they may be wrong); 'synced': a person's words that an AI timed. */
  ai?: 'made' | 'synced' | null
  ai_model?: string | null
  /** For 'synced': how well the timing matched the words, in percent. */
  ai_match?: number | null
}

/** A song found by its words, with the line that matched. */
export interface LyricHit {
  track: Track
  /** The line that matched, or two joined by " / ". */
  line: string
  /** "phrase" (the words in order), "words" (every word) or "close" (most). */
  how?: 'phrase' | 'words' | 'close'
}

export interface LyricsStatus {
  songs: number
  synced: number
  plain: number
  instrumental: number
  unread: number
  not_looked_up: number
  /** Songs whose lyrics came from an imported zip. */
  imported: number
  /** Songs whose lyrics an AI made by listening. */
  ai: number
  /** Songs with lyrics an admin removed as bad. */
  blocked: number
  running: boolean
  phase: '' | 'reading' | 'looking up'
}

export interface EditorNode {
  name: string
  path: string
  songs: number
  /** It has folders of its own (an album folder has none). */
  has_folders: boolean
  /** Library folders only: changes are allowed in it. */
  editable: boolean | null
}

/** What the editor changes: DJINN's own copy, or the files. */
export type EditTarget = 'database' | 'library'

/** The fields the editor's grid has columns of its own for. */
export type EditorCoreField = 'title' | 'artist' | 'album' | 'album_artist' | 'track_no' | 'disc_no' | 'year' | 'genre'

/** What the editor changes: a field of its own, or one of the file's
 * other tags ("x:Composer"; only in the files). */
export type EditorField = EditorCoreField | `x:${string}`

export interface EditorChange {
  id: number
  field: EditorField
  /** null: back to the file's (database), or taken out of the file. */
  value: string | null
}

export interface EditorApplied {
  songs: number
  failed: { id: number; error: string }[]
  /** The approval's number in the history, when files were written. */
  batch: number | null
}

/** One approval that wrote files. */
export interface EditorBatch {
  batch: number
  made_at: number
  made_by: string | null
  files: number
  /** tags, cover, rename, or undo-... */
  kinds: string
  undone_at: number | null
  /** Its files went out with the trash: it can't be undone. */
  final_at: number | null
}

/** Where a release comes from. */
export type ReleaseSource = 'discogs' | 'musicbrainz' | 'deezer' | 'itunes' | 'spotify'

/** An album lookup source in the admin's order: switched on there, and
 * whether it has what it needs (a token, a contact, an app). */
export interface LookupSource {
  source: ReleaseSource
  on: boolean
  ready: boolean
}

/** A release found, before its tracks are fetched. */
export interface ReleaseHit {
  source: ReleaseSource
  id: string
  title: string
  artist: string
  date: string | null
  country: string | null
  format: string | null
  tracks: number
  note: string | null
}

export interface ReleaseTrack {
  disc: number
  number: number
  title: string
  /** The track's own artist when it isn't the release's. */
  artist: string | null
  genre?: string | null
  length_ms: number | null
  extra?: Record<string, string>
}

export interface Release {
  source: ReleaseSource
  id: string
  title: string
  artist: string
  year: number | null
  genre?: string | null
  has_cover?: boolean
  extra?: Record<string, string>
  tracks: ReleaseTrack[]
}

/** What happens once files have moved. */
export interface EditorAfterMove {
  /** Folders left with no songs go to the trash, with what's left in them. */
  remove_empty?: boolean
  /** Each new folder gets a folder.jpg of its album's cover. */
  folder_art?: boolean
}

export interface EditorRenamed {
  id: number
  from: string
  to: string
  problem: string | null
}

export interface EditorSong {
  id: number
  path: string
  title: string
  artist: string | null
  album: string | null
  album_artist: string | null
  track_no: number | null
  disc_no: number | null
  year: number | null
  genre: string | null
  album_id: number | null
  art_hash: string | null
  duration_ms: number | null
  /** Its folder allows changes to the file. */
  editable: boolean
  /** Where it is inside its library folder, led by that folder's name
   * (for a file waiting in an import, the name it came with). */
  rel_path: string
  /** Waiting in an import, not in the library yet. */
  staged?: boolean
  /** Its lyrics: 0 none, 1 words, 2 timed. */
  lyrics: number
  /** 1 when it has no words to sing. */
  instrumental: number
  /** AI lyrics work asked for or under way, like "listen asked", "sync
   * working" or (an import's) "listen after adding". */
  ai_job: string | null
  /** What the file says (editing the library); null if it couldn't be read. */
  file: {
    title: string
    artist: string | null
    album: string | null
    album_artist: string | null
    track_no: number | null
    disc_no: number | null
    year: number | null
    genre: string | null
    /** The file's other text tags (Composer, Comment, Label...). */
    extra?: Record<string, string>
  } | null
}

/** What the editor's lyrics tools did with each song. */
export interface EditorLyricsOutcomes {
  songs: {
    id: number
    /** had, timed, words, instrumental, none, asked (the AI), skipped or failed. */
    result: string
    error?: string
  }[]
  /** The AI listener takes work; asked songs wait until it does. */
  ai_on: boolean
}

/** What a song's sound was identified as, if anything. */
export interface EditorHeard {
  id: number
  found: {
    score: number
    title: string
    artist: string
    album: string | null
    year: number | null
    genre: string | null
  } | null
  error?: string
}

/** An album brought into the editor, waiting to go into the library. */
export interface EditorImport {
  batch: number
  files: number
  started_at: number
  album: string | null
  artist: string | null
}

export type CompareWhy = 'correction' | 'tidied' | 'identified' | 'other'

export interface CompareDiff {
  field: string
  /** What DJINN holds. */
  database: string | null
  /** What the file says. */
  file: string | null
  why: CompareWhy
}

/** What a quarantine would do (or did): each file from and to, why some can't go. */
export interface QuarantinePlan {
  files: EditorRenamed[]
  /** The size of the files that go. */
  bytes: number
  /** Space free in the library folder they go to, when the system says. */
  free: number | null
  batch: number | null
}

export interface EditableFolder {
  path: string
  name: string
  editable: boolean
}

export interface CompareSong {
  track_id: number
  path: string
  folder: string
  title: string
  artist: string | null
  diffs: CompareDiff[]
}

export interface CompareRun {
  started_at: number
  finished_at: number | null
  total: number
  done: number
  differing: number
  unreadable: number
  counts: { field: string; why: CompareWhy; songs: number }[]
  folders: { path: string; songs: number; differing: number; unreadable: number }[]
  error: string | null
}

export interface CompareShown {
  running: boolean
  run: CompareRun | null
  matching: number
  songs: CompareSong[]
}

/** How strict the lock on library changes is. */
export type ProtectedLevel = 'off' | 'medium' | 'max'

export interface ProtectedStatus {
  level: ProtectedLevel
  /** This session has the protected areas open (always true when off). */
  open: boolean
  seconds_left: number | null
  /** The admin has two-step turned on, so the strictest level asks for a code. */
  two_step: boolean
  audit_on: boolean
  audit_count: number
  /** The host's recovery command was used (until dismissed). */
  recovery_used: { at: number; username: string } | null
}

export interface AuditEntry {
  id: number
  at: number
  user_id: number | null
  username: string
  ip: string | null
  kind: string
  detail: string
}

export interface AiWorkStatus {
  on: boolean
  new_songs: boolean
  sync_plain: boolean
  /** Main isolates vocals for helping nodes when it can. */
  vocals_for_nodes: boolean
  /** Songs a node wasn't sure of go to this computer's listener. */
  second_opinion: boolean
  /** Songs waiting for that second opinion. */
  waiting_second: number
  /** While nodes wait for work, this computer's listener leaves new songs to them. */
  nodes_first: boolean
  /** The least an AI's lyrics must score to be kept, in percent. */
  min_match: number
  /** Genres whose songs get no AI lyrics. */
  skip_genres: string[]
  counts: {
    waiting_listen: number
    waiting_sync: number
    working: number
    /** Vocals isolated here, waiting for a node. */
    prepared: number
    done: number
    /** Results under the minimum score. */
    low_score: number
    /** Songs that failed: an error, or nothing sent back. */
    failed: number
  }
  held: { reason: 'music' } | { reason: 'hours'; from: number; until: number } | null
  keys: string[]
  workers: {
    name: string
    label: string
    node: boolean
    last_seen: number
    done: number
    failed: number
    /** Seconds of work per minute of song. */
    secs_per_minute: number | null
  }[]
  /** Every node switched on to help, and what it's doing. */
  helpers: AiHelper[]
  /** What this computer is working on: vocals it's separating, and what it listens to. */
  this_computer: (AiHeldSong & { what: 'strip' | 'listen' | 'second' | 'check' })[]
  /** Songs lined up for a listener: second opinions first, then separated vocals (up to 50). */
  lined_up: { track_id: number; kind: string; artist: string | null; title: string; second: boolean; since: number | null }[]
}

/** A song a worker is working on. */
export interface AiHeldSong {
  worker: string
  track_id: number
  kind: 'listen' | 'sync'
  artist: string | null
  title: string
  taken_at: number
}

/** A node switched on to help with AI lyrics. */
export interface AiHelper {
  node_id: number
  name: string
  /** When it last checked in. */
  last_seen: number | null
  /** What it says about its helper: phase "off", "installing", "ready",
   * "working", "paused" or "failed", and why (for "paused", a word such as
   * "music"). */
  report: { phase: string; detail: string | null; model: string | null }
  /** When it last asked for work, and what this computer answered. */
  asked_at: number | null
  answer: 'given' | 'no_songs' | 'waiting_vocals' | 'work_off' | null
  done: number
  low: number
  failed: number
  secs_per_minute: number | null
  working_on: AiHeldSong[]
}

export interface AiListenerStatus {
  installed: boolean
  installing: boolean
  running: boolean
  /** Vocal isolation is installed, so it can isolate vocals for nodes. */
  can_isolate: boolean
  python: string | null
  ffmpeg: boolean
  nvidia: boolean
  model: string
  vocals: boolean
  auto_start: boolean
  /** Where the listener runs while vocals are stripped: beside the stripper on the graphics card, or on the processor. */
  listen_on: 'gpu' | 'cpu'
  /** Songs whose vocals are separated at once (1 to 3). */
  strippers: number
  /** The vocal stripper is running beside the listener. */
  stripping: boolean
  /** Stopped while there's nothing to do; starts again by itself. */
  resting: boolean
  /** Rest while there's nothing to do (the setting). */
  rest: boolean
  error: string | null
  log: string[]
}

/** What the last lyrics zip import did. */
export interface LyricsImportReport {
  saved_ai: number
  file: string
  replace: boolean
  even_if_unasked: boolean
  started_at: number
  finished_at: number | null
  total: number
  done: number
  saved_timed: number
  saved_plain: number
  had_lyrics: number
  kept_import: number
  waiting_lrclib: number
  blocked: number
  instrumental: number
  empty: number
  too_big: number
  ignored: number
  not_matched: number
  ambiguous: number
  mismatched: number
  warning_count: number
  warnings: { entry: string; reason: string }[]
  error: string | null
}

export interface LyricsImportStatus {
  running: boolean
  report: LyricsImportReport | null
}

export interface LyricsSettings {
  lookup: boolean
  page: boolean
  /** Show a note on lyrics an AI worked on. */
  ai_note: boolean
}

/** Another DJINN box playing a room on its own speakers. */
export interface HouseNode {
  id: number
  node_id: string
  name: string
  status: 'pending' | 'approved'
  room_id: number
  address: string | null
  /** The addresses the node says it has itself, one per line; empty until it says. */
  addresses: string
  version: string | null
  platform: string | null
  /** "test <commit> ..." when the node runs a test build. */
  build_label: string | null
  /** Runs the same build as Main. */
  same_build: boolean
  requested_at: number
  approved_at: number | null
  last_seen: number | null
  /** The code the node's own screen shows, to compare. */
  code: string
  audio: NodeAudio
  /** The speakers the node reported. */
  speakers: NodeSpeaker[]
  /** Helps with AI lyrics while it isn't playing or showing visuals. */
  ai_help: boolean
  /** The model chosen for it; null for the suggested one. */
  ai_model: string | null
  ai: NodeAi
}

/** A node's AI lyrics helper, as it reported it. */
export interface NodeAi {
  /** off, installing, ready, working, paused or failed. */
  phase: string
  detail: string | null
  python: string | null
  threads: number | null
  memory_mb: number | null
  /** The model installed. */
  model: string | null
  /** The speed test: milliseconds to hear 30 seconds. */
  bench_ms: number | null
  /** The model suggested for it, and the one it uses. */
  suggested: string
  using: string
  /** Seconds of work per minute of song, once it has done some. */
  secs_per_minute: number | null
}

/** A node's speaker settings, kept on Main. */
export interface NodeAudio {
  /** Device id; null for the system default. */
  device: string | null
  delay_ms: number
  /** Volume trim, 0 to 1. */
  trim: number
  /** More speakers on the same node, each with its own device, delay and
   * trim; the first is `device`, `delay_ms` and `trim` above. */
  outputs?: NodeOutput[]
  equalizer: EqualizerSettings
  /** What to do once Main is gone and what was loaded has played. */
  offline: 'stop' | 'cached'
  /** Plays straight through instead of correcting itself against Main. */
  free_run?: boolean
  /** What a screen plugged into the node shows: 'status', 'off', or pages
   * to try in order ('lyrics', 'visual', 'visual_lyrics', 'tv') joined by commas; '' (or
   * missing) follows its room's display setting. */
  screen?: string
  /** The node's own visualizers, or null to follow the house's. */
  visual?: import('./visuals').Visuals | null
  /** Songs, playing and coming up, the node keeps copies of. */
  cache_ahead?: number
}

/** One more speaker on a node. */
export interface NodeOutput {
  device: string | null
  delay_ms: number
  trim: number
}

export interface NodeSpeaker {
  id: string
  name: string
  is_default: boolean
}

/** Another DJINN whose music shows in this library, and the other way round. */
export interface LinkedServer {
  id: number
  server_id: string
  name: string
  address: string
  /** asking: this server asked. waiting: it asked this one. declined: it said no. */
  status: 'asking' | 'waiting' | 'linked' | 'declined'
  /** The code both screens show, while asking or waiting. */
  code: string | null
  /** Short form of the other server's certificate. */
  security_code: string
  /** Library folders this server shares with it. */
  shared: string[]
  their_folders: number
  their_songs: number
  version: string | null
  requested_at: number
  linked_at: number | null
  last_contact: number | null
  last_heard: number | null
  reachable: boolean
  problem: string | null
  /** Their songs showing in this library. */
  in_library: number
  /** Their songs left out because this library has its own copy. */
  already_yours: number
  /** This server lets them keep copies, and for how many hours once it can't be reached (null: no end). */
  copies_allowed: boolean
  lease_hours: number | null
  /** They let this server keep copies, and their lease. */
  their_copies: boolean
  their_lease_hours: number | null
  /** What this server keeps of their music. */
  keep: LinkKeep
  /** Copies kept of their songs, and their size in bytes. */
  kept: number
  kept_bytes: number
}

export type LinkKeep = 'never' | 'played' | 'chosen' | 'everything'

export interface CopyPatterns {
  regular: string
  various: string
  soundtracks: string
  genres: string[]
  genre_pattern: string
  number_letter: string
}

export interface CopySettings {
  /** Where copies go; empty until chosen. */
  folder: string
  /** The most kept in all, in GB; 0 for no limit. */
  max_gb: number
  patterns: CopyPatterns
}

export interface CopySettingsAnswer extends CopySettings {
  kept_bytes: number
  free: number | null
}

export interface LinkList {
  join_open: boolean
  /** The most linked servers may download from here, kilobits a second (0 for no limit). */
  upload_kbps: number
  security_code: string | null
  /** The library's folders, to pick what to share. */
  folders: string[]
  links: LinkedServer[]
}

export interface NodeList {
  join_open: boolean
  /** This server's security code, which a node shows when it first connects. */
  security_code: string | null
  nodes: HouseNode[]
}

/** An area with its own speakers; its own party unless linked to another. */
export interface Room {
  id: number
  name: string
  /** The room this one plays along with; null plays its own. */
  linked_to: number | null
  position: number
}

export interface RoomList {
  rooms: Room[]
  /** The room this person is in. */
  mine: number
}

/** A speaker in a room's timing: one of Main's outputs or a node. */
export interface TimingSpeaker {
  kind: 'output' | 'node'
  id: number
  /** Which of a node's speakers (0 is its first). */
  output: number
  name: string
  delay_ms: number
}

export interface RoomTiming {
  speakers: TimingSpeaker[]
  max_ms: number
}

/** Shelves to find something to play (GET /api/discover). */
export interface Discover {
  /** Playlist ideas from what you listen to. */
  mixes: { kind: 'artist' | 'genre'; id: number; name: string; art_hash: string | null }[]
  /** Shelves that come and go. */
  more: { kind: 'decade' | 'genre' | 'listened' | 'like_song'; name: string; songs: Track[]; albums: Album[]; artists: ArtistSummary[] }[]
  speed_dial: { kind: 'artist' | 'album'; id: number; name: string; art_hash: string | null }[]
  forgotten: Track[]
  genres: { name: string; songs: number }[]
  listen_again: Track[]
  new_albums: Album[]
  popular_songs: Track[]
  because: { artist: ArtistSummary; similar: ArtistSummary[] } | null
  explore: ArtistSummary[]
}

export type GenreSource = 'discogs' | 'deezer' | 'apple' | 'musicbrainz' | 'spotify'

export interface GenreSourceSetting {
  source: GenreSource
  on: boolean
}

/** Where writing DJINN's genres into the song files has got to. */
export interface GenreFiles {
  running: boolean
  done: number
  total: number
  written: number
  same: number
  view_only: number
  failed: number
  batch: number | null
  finished_at: number | null
}

/** Admin > Library's genre sources and the lookups' progress. */
/** One source's part in an album lookup run. */
export interface SourceCount {
  source: GenreSource
  asked: number
  found: number
  known?: number
  stopped: string | null
}

export interface GenreSources {
  sources: (GenreSourceSetting & { missing: string | null })[]
  has_discogs_token: boolean
  musicbrainz_contact: string
  on: boolean
  running: boolean
  progress: { running: boolean; source: GenreSource | null; done: number; total: number; found: number; by_source: SourceCount[] }
  last: {
    asked: number
    found: number
    checked?: number
    albums_found?: number
    unavailable: [GenreSource, string][]
    by_source?: SourceCount[]
  } | null
  finished_at: number | null
  counts: { songs: number; albums: number; artists: number; corrections: number; answers: number }
  /** Where every album stands on genres, for the whole library. */
  totals: { albums: number; with_genre: number; unlisted: number; not_found: number; waiting: number }
  unknown: UnknownWord[]
}

/** The admin's own words for genres the list lacks, and the list's genres. */
/** One word of a genre typed by hand, as the genre list reads it. */
export interface GenreCheck {
  word: string
  /** The list's genre (or genres, comma separated), if it knows the word. */
  genre: string | null
  /** The admin chose to leave this word out. */
  left_out: boolean
}

/** A word the genre list doesn't know, from the sources or typed by hand. */
export interface UnknownWord {
  word: string
  albums: number
  by_hand: boolean
}

/** An album a source gave an unlisted word for. */
export interface WordAlbum {
  id: number
  title: string
  artist: string
  sources: string[]
  /** Everything those sources gave. */
  genres: string
}

export interface GenreWords {
  /** Word to genre; "" leaves it out. */
  words: Record<string, string>
  names: string[]
}
