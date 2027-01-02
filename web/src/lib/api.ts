import { t } from './i18n.svelte'
import type { Visuals } from './visuals'
import type {
  MoodState,
  PartySchedule,
  RoomTiming,
  TimingSpeaker,
  About,
  Room,
  RoomList,
  NodeAudio,
  LinkList,
  LinkKeep,
  CopyPatterns,
  CopySettings,
  CopySettingsAnswer,
  LinkedServer,
  NodeList,
  Lyrics,
  LyricHit,
  LyricsSettings,
  EditorNode,
  EditTarget,
  EditorChange,
  EditorHeard,
  EditorImport,
  EditorLyricsOutcomes,
  EditorApplied,
  EditorBatch,
  EditorRenamed,
  QuarantinePlan,
  EditorAfterMove,
  Release,
  ReleaseHit,
  LookupSource,
  ReleaseSource,
  EditorSong,
  EditableFolder,
  AiListenerStatus,
  AiWorkStatus,
  CompareShown,
  AuditEntry,
  ProtectedLevel,
  ProtectedStatus,
  LyricsImportStatus,
  LyricsStatus,
  ConvertSettings,
  Submission,
  UploadSettings,
  GoHome,
  GoPlaylist,
  GoPlaylistDetail,
  GoPrefs,
  GoResume,
  LikeKind,
  BlockKind,
  GoBlock,
  Liked,
  LikedIds,
  PlayLinks,
  Played,
  GoAppRelease,
  GoKeepRules,
  GoStatus,
  NeedsCode,
  SignIn,
  TwoStepSetup,
  TwoStepStatus,
  AccountRole,
  AccountStatus,
  Device,
  Invite,
  SignupSettings,
  AiOptions,
  AiStatus,
  Album,
  Discover,
  AlbumDetail,
  AlbumFilter,
  AlbumSort,
  ArtistSort,
  ArtistDetail,
  ArtistPicture,
  UnsplashChoice,
  ArtCacheStatus,
  ArtistSummary,
  AudioDevice,
  CastList,
  Described,
  EntryKind,
  FolderListing,
  GenreMap,
  Jump,
  GenrePage,
  GuestSummary,
  IdentificationRow,
  IdentifyStatus,
  Learned,
  LibraryStatus,
  LibraryRoot,
  LogSettings,
  SaveLogSettings,
  Mode,
  NowPlaying,
  OutputConfig,
  OutputList,
  OutputStatus,
  Page,
  GoYear,
  Wish,
  SearchHistory,
  Stats,
  StatsFilter,
  HistoryCounts,
  ScheduledCheck,
  DuplicateListing,
  ProblemItem,
  ProblemKind,
  ProblemLook,
  ProblemSummary,
  BuiltIn,
  BuiltInListItem,
  BuiltInSongs,
  GenreKinds,
  ModeDetail,
  ModeFound,
  ModePreview,
  ModeRule,
  NamedModeRule,
  PartyStyle,
  PlayerState,
  ImportResult,
  ShareTarget,
  PlaylistCheck,
  PlaylistDetail,
  PlaylistEntry,
  PlaylistListItem,
  PlaylistSummary,
  QueueItem,
  RadioSeed,
  ReplayGainMode,
  ReplayGainSettings,
  EqualizerSettings,
  RequestLogEntry,
  Role,
  ScanProgress,
  SearchResults,
  Settings,
  SmartPlay,
  GoTaste,
  SmartPlaySettings,
  StartResponse,
  SystemReset,
  SystemStatus,
  ServerPorts,
  TagChange,
  UploadedBackup,
  LyricsFilter,
  Track,
  TrackSort,
  TrackEdit,
  TrackTags,
  User,
  Mp3Check,
  LyricsCheck,
  LyricsClean,
  LyricsFiles,
  LyricsTagsAsk,
  LyricsVerify,
  GenreGroups,
  WebTree,
  GenreGroupChoice,
} from './types'

export class ApiError extends Error {
  constructor(
    public status: number,
    message: string,
  ) {
    super(message)
  }
}

let unauthorized: (() => void) | null = null

/** Called when the server turns a request down for want of a sign-in. A wrong password answers the same, so check. */
export function onUnauthorized(handler: () => void) {
  unauthorized = handler
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    headers: body === undefined ? undefined : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) {
    if (res.status === 401) unauthorized?.()
    let message = t('api.failed', { status: res.status })
    try {
      const data = await res.json()
      if (typeof data?.error === 'string') message = data.error
    } catch {
      // Not JSON; keep the generic message.
    }
    throw new ApiError(res.status, message)
  }
  const isJson = res.headers.get('content-type')?.includes('application/json')
  if (res.status === 204 || !isJson) return undefined as T
  return res.json() as Promise<T>
}

/** A stats filter as query parameters. */
export function statsQuery(filter: StatsFilter): string {
  const params = new URLSearchParams()
  if (filter.from != null) params.set('from', String(filter.from))
  if (filter.until != null) params.set('until', String(filter.until))
  if (filter.user != null) params.set('user', String(filter.user))
  params.set('party', String(filter.party))
  params.set('go', String(filter.go))
  return params.toString()
}

const get = <T>(path: string) => request<T>('GET', path)
const post = <T>(path: string, body?: unknown) => request<T>('POST', path, body ?? {})
const put = <T>(path: string, body: unknown) => request<T>('PUT', path, body)
const patch = <T>(path: string, body: unknown) => request<T>('PATCH', path, body)
const del = <T>(path: string) => request<T>('DELETE', path)

export const api = {
  me: () => get<User>('/me'),
  login: (username: string, password: string) => post<User | NeedsCode>('/auth/login', { username, password }),
  finishTwoStep: (ticket: string, code: string) => post<User>('/auth/two-step', { ticket, code }),
  changePassword: (current: string, next: string) => post<void>('/me/password', { current, new: next }),
  changeUsername: (username: string, currentPassword: string) =>
    post<User>('/me/username', { username, current_password: currentPassword }),
  twoStep: () => get<TwoStepStatus>('/me/two-step'),
  /** `code` is a current (or recovery) code, needed when two-step is already on. */
  startTwoStep: (password: string, code = '') => post<TwoStepSetup>('/me/two-step/start', { password, code }),
  confirmTwoStep: (code: string) => post<{ recovery_codes: string[] }>('/me/two-step/confirm', { code }),
  turnOffTwoStep: (password: string, code: string) => post<void>('/me/two-step/off', { password, code }),
  myDevices: () => get<Device[]>('/me/sessions'),
  appPassword: () => get<{ exists: boolean }>('/me/app-password'),
  adminLevel: () => get<{ level: 'basic' | 'advanced' }>('/me/admin-level'),
  setAdminLevel: (level: 'basic' | 'advanced') => put<{ level: string }>('/me/admin-level', { level }),
  newAppPassword: (password: string) => post<{ password: string }>('/me/app-password', { password }),
  removeAppPassword: () => del<void>('/me/app-password'),
  signOutMyDevice: (id: number) => del<void>(`/me/sessions/${id}`),
  signOutMyOtherDevices: () => del<void>('/me/sessions'),
  /** DJINN GO: a short-lived link to a song's file (GO port only). */
  playLinks: (trackId: number, convert = false) =>
    get<PlayLinks>(`/go/play/${trackId}${convert ? '?convert=1' : ''}`),
  convertSettings: () => get<ConvertSettings & { cache_used_mb: number }>('/go/convert'),
  saveConvertSettings: (s: ConvertSettings) => put<ConvertSettings & { cache_used_mb: number }>('/go/convert', s),
  goHome: () => get<GoHome>('/go/home'),
  goAddress: (here: string) =>
    get<{ url: string; qr_svg: string; others: string[] }>(`/go/address?here=${encodeURIComponent(here)}`),
  goLiked: () => get<Liked>('/go/likes'),
  goLikedIds: () => get<LikedIds>('/go/likes/ids'),
  goLike: (kind: LikeKind, id: number, on: boolean) =>
    on ? put<void>(`/go/likes/${kind}/${id}`, {}) : del<void>(`/go/likes/${kind}/${id}`),
  goPlayed: (trackId: number, msPlayed: number, playLess = false) =>
    post<void>('/go/plays', { track_id: trackId, ms_played: Math.round(msPlayed), play_less: playLess }),
  goHistory: (offset = 0) => get<Played[]>(`/go/history?offset=${offset}`),
  goYear: (year?: number) => get<GoYear>(year ? `/go/year?year=${year}` : '/go/year'),
  goResume: () => get<GoResume | null>('/go/resume'),
  goGenreLike: (name: string, on: boolean) =>
    on
      ? put<void>(`/go/genre-likes/${encodeURIComponent(name)}`, {})
      : del<void>(`/go/genre-likes/${encodeURIComponent(name)}`),
  goBlocks: () => get<GoBlock[]>('/go/blocks'),
  setGoBlock: (kind: BlockKind, ref: string, on: boolean) =>
    on
      ? put<void>(`/go/blocks/${kind}/${encodeURIComponent(ref)}`, {})
      : del<void>(`/go/blocks/${kind}/${encodeURIComponent(ref)}`),
  goPrefs: () => get<GoPrefs>('/go/prefs'),
  setGoPrefs: (prefs: Partial<GoPrefs>) => put<void>('/go/prefs', prefs),
  goSaveResume: (queue: number[], position: number, positionMs: number) =>
    put<void>('/go/resume', { queue, position, position_ms: Math.round(positionMs) }),
  goPlaylists: () => get<GoPlaylist[]>('/go/playlists'),
  goPlaylist: (id: number) => get<GoPlaylistDetail>(`/go/playlists/${id}`),
  goCreatePlaylist: (name: string, songs: number[] = []) =>
    post<GoPlaylistDetail>('/go/playlists', { name, songs }),
  goUpdatePlaylist: (id: number, changes: { name?: string; shared?: boolean }) =>
    patch<void>(`/go/playlists/${id}`, changes),
  goDeletePlaylist: (id: number) => del<void>(`/go/playlists/${id}`),
  goAddToPlaylist: (id: number, songs: number[]) => post<void>(`/go/playlists/${id}/songs`, { songs }),
  goSetPlaylistSongs: (id: number, songs: number[]) => put<void>(`/go/playlists/${id}/songs`, { songs }),
  goRadio: (trackId: number, exclude: number[] = []) =>
    get<Track[]>(`/go/radio/${trackId}${exclude.length ? `?exclude=${exclude.join(',')}` : ''}`),
  goWild: (exclude: number[] = []) => get<Track[]>(`/go/wild${exclude.length ? `?exclude=${exclude.join(',')}` : ''}`),
  mySubmissions: () => get<Submission[]>('/go/submissions'),
  withdrawSubmission: (id: number) => del<void>(`/go/submissions/${id}`),
  waitingSubmissions: () => get<Submission[]>('/submissions'),
  approveSubmission: (id: number) => post<void>(`/submissions/${id}/approve`),
  declineSubmission: (id: number, note: string) => post<void>(`/submissions/${id}/decline`, { note }),
  uploadSettings: () => get<UploadSettings>('/submissions/settings'),
  saveUploadSettings: (s: UploadSettings) => put<UploadSettings>('/submissions/settings', s),
  goStatus: () => get<GoStatus>('/go/status'),
  goApp: () => get<GoAppRelease | null>('/go/app'),
  saveGoSettings: (settings: { encryption: boolean; keep: GoKeepRules; server_name: string; discoverable: boolean; enabled: boolean; allow_remote: boolean; allow_plain_remote: boolean; https_hostname: string; upnp: boolean; trusted_proxies: string; admin_two_step: boolean }) =>
    put<GoStatus>('/go/settings', settings),
  signIns: (offset = 0, limit = 50) => get<{ items: SignIn[]; total: number }>(`/sign-ins?offset=${offset}&limit=${limit}`),
  clearSignIns: (keepDays: number) => del<{ cleared: number }>(`/sign-ins?older_than_days=${keepDays}`),
  turnOffUserTwoStep: (id: number) => del<void>(`/users/${id}/two-step`),
  logout: () => post<void>('/auth/logout'),
  bootstrapStatus: () => get<{
      needed: boolean
      open?: boolean
      address?: string | null
      mains?: { name: string; address: string; joining: boolean }[]
    }>('/auth/bootstrap'),
  mode: () => get<Mode>('/auth/mode'),
  joinAsGuest: (name: string) => post<User>('/auth/guest', { name }),
  /** A User when signed in right away; { pending: true } when the account waits for approval. */
  signUp: (username: string, password: string, invite?: string) =>
    post<User | { pending: true }>('/auth/signup', { username, password, invite }),
  checkInvite: (token: string) => get<{ role: string }>(`/auth/invite/${encodeURIComponent(token)}`),
  bootstrapNode: (token: string) => post<void>('/auth/bootstrap/node', { token }),
  bootstrap: (token: string, username: string, password: string) =>
    post<User>('/auth/bootstrap', { token, username, password }),

  search: (q: string) => get<SearchResults>(`/search?q=${encodeURIComponent(q)}`),
  /** The query read by the AI reader; takes a few seconds. */
  searchWait: () => get<{ wait_ms: number }>('/search/wait'),
  ask: (q: string) => get<Described | null>(`/search/ask?q=${encodeURIComponent(q)}`),
  searchLyrics: (q: string, limit: number) =>
    get<{ hits: LyricHit[]; more: boolean; hidden?: boolean }>(`/search/lyrics?q=${encodeURIComponent(q)}&limit=${limit}`),
  trackLyrics: (id: number) => get<Lyrics | null>(`/tracks/${id}/lyrics`),
  lyricsStatus: () => get<LyricsStatus>('/lyrics/status'),
  lyricsSettings: () => get<LyricsSettings>('/lyrics/settings'),
  setLyricsSettings: (settings: LyricsSettings) => put<void>('/lyrics/settings', settings),
  recheckLyrics: () => post<void>('/lyrics/recheck'),
  aiWork: () => get<AiWorkStatus>('/ai-work'),
  setAiWork: (s: {
    on: boolean
    new_songs: boolean
    sync_plain: boolean
    vocals_for_nodes: boolean
    second_opinion: boolean
    nodes_first: boolean
    min_match?: number
    skip_genres?: string[]
  }) =>
    put<void>('/ai-work/settings', s),
  makeAiWorkerKey: (name: string) => post<{ name: string; key: string }>('/ai-work/keys', { name }),
  removeAiWorkerKey: (name: string) => del<void>(`/ai-work/keys/${encodeURIComponent(name)}`),
  retryAiWork: () => post<void>('/ai-work/retry'),
  aiListener: () => get<AiListenerStatus>('/ai-listener'),
  setAiListener: (s: {
    model: string
    vocals: boolean
    auto_start: boolean
    listen_on: 'gpu' | 'cpu'
    strippers: number
    rest: boolean
  }) =>
    put<void>('/ai-listener/settings', s),
  installAiListener: () => post<void>('/ai-listener/install'),
  startAiListener: () => post<void>('/ai-listener/start'),
  stopAiListener: () => post<void>('/ai-listener/stop'),
  libraryCompare: (offset: number, field?: string, why?: string, folder?: string) =>
    get<CompareShown>(
      `/library/compare?offset=${offset}${field ? `&field=${field}` : ''}${why ? `&why=${why}` : ''}${folder ? `&folder=${encodeURIComponent(folder)}` : ''}`,
    ),
  editorTree: (path: string) =>
    get<{ folders: EditorNode[]; songs_here: number }>(`/editor/tree?path=${encodeURIComponent(path)}`),
  /** A folder's songs, or with `search` (words split by |) songs found across the library. */
  editorSongs: (folder: string, offset: number, files: boolean, search = '') =>
    get<{ total: number; editable: boolean; songs: EditorSong[] }>(
      `/editor/songs?folder=${encodeURIComponent(folder)}&offset=${offset}&files=${files}&search=${encodeURIComponent(search)}`,
    ),
  /** Approves the editor's changes: into DJINN's database or the files. */
  editorApply: (target: EditTarget, changes: EditorChange[]) =>
    post<EditorApplied>('/editor/apply', { target, changes }),
  editorHistory: () => get<EditorBatch[]>('/editor/history'),
  editorUndo: (batch: number) => post<EditorApplied>(`/editor/undo/${batch}`),
  /** A new cover for songs (a JPEG or PNG), or with `file` null: `remove`
   * takes it out, `reset` (database) goes back to the file's. */
  editorCover: async (target: EditTarget, ids: number[], file: File | null, how: 'set' | 'remove' | 'reset') => {
    const query = `target=${target}&ids=${ids.join(',')}${how === 'remove' ? '&remove=true' : ''}${how === 'reset' ? '&reset=true' : ''}`
    const res = await fetch(`/api/editor/cover?${query}`, { method: 'POST', body: file ?? new Blob([]) })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? t('api.failed', { status: res.status }))
    return data as EditorApplied
  },
  /** Puts another song file in place of a song's, keeping the song. */
  editorReplace: async (id: number, file: File) => {
    const res = await fetch(`/api/editor/replace/${id}?name=${encodeURIComponent(file.name)}`, { method: 'POST', body: file })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? t('api.failed', { status: res.status }))
    return data as EditorApplied
  },
  editorRename: (ids: number[], pattern: string, preview: boolean, after: EditorAfterMove = {}) =>
    post<{ files: EditorRenamed[]; batch: number | null }>('/editor/rename', { ids, pattern, preview, ...after }),
  /** Moves songs to a folder (keeping their names), or sets them aside out of the library. */
  /** Moves songs to a folder (keeping their names), or deletes them to the trash. */
  editorMove: (ids: number[], to: { folder: string } | { delete: true }, preview: boolean, after: EditorAfterMove = {}) =>
    post<{ files: EditorRenamed[]; batch: number | null }>('/editor/move', { ids, ...to, preview, ...after }),
  /** Copies songs to a folder, where they become songs of their own. */
  editorCopy: (ids: number[], folder: string, preview: boolean) =>
    post<{ files: EditorRenamed[]; batch: number | null }>('/editor/copy', { ids, folder, preview }),
  editorTrash: () => get<{ files: number; bytes: number }>('/editor/trash'),
  editorEmptyTrash: () => del<{ files: number; bytes: number }>('/editor/trash'),
  /** Writes folder.jpg in these songs' folders from their album cover. */
  editorFolderArt: (ids: number[], replace: boolean) => post<EditorApplied>('/editor/folder-art', { ids, replace }),
  /** Writes a length header into variable bit rate MP3s that have none. */
  editorMp3Length: (ids: number[], preview: boolean, batch: number | null = null) =>
    post<{ files: EditorRenamed[]; batch: number | null }>('/editor/mp3-length', { ids, preview, batch }),
  /** Starts measuring songs with no loudness data (with the sound analysis). */
  measureLoudness: () => post<{ started: boolean }>('/library/problems/measure'),
  /** How many days songs that went missing are listed (0: not listed). */
  vanishedDays: () => get<{ days: number }>('/library/problems/vanished-days'),
  setVanishedDays: (days: number) => put<void>('/library/problems/vanished-days', { days }),
  mp3Check: () => get<Mp3Check>('/library/mp3-check'),
  genreFold: () => get<Record<string, string>>('/genre-groups/fold'),
  genreGroups: () => get<GenreGroups>('/genre-groups'),
  genreWeb: () => get<WebTree>('/genre-web'),
  setGenreGroupsOn: (on: boolean) => put<void>('/genre-groups/enabled', { on }),
  genreGroupChoices: () => get<{ choices: GenreGroupChoice[] }>('/genre-groups/choices'),
  autoGenreGroups: (containers: number) =>
    post<{ containers: number; grouped: number }>('/genre-groups/auto', { containers }),
  createGenreGroup: (name: string) => post<{ id: number }>('/genre-groups', { name }),
  renameGenreGroup: (id: number, name: string) => put<void>(`/genre-groups/${id}`, { name }),
  deleteGenreGroup: (id: number) => del<void>(`/genre-groups/${id}`),
  placeGenre: (genre: string, group: number | null) => put<void>('/genre-groups/place', { genre, group }),
  freeGenre: (genre: string) => del<void>(`/genre-groups/free/${encodeURIComponent(genre)}`),
  clearGenreGroups: () => del<void>('/genre-groups'),
  mp3CheckAgain: () => post<void>('/library/mp3-check'),
  /** Track and disc numbers for an album's songs from MusicBrainz. */
  editorTracklist: (albumId: number) =>
    get<{
      release: string
      tracks: number
      suggested: { id: number; disc_no: number; track_no: number }[]
      unmatched: number
    }>(`/editor/tracklist?album_id=${albumId}`),
  /** Every MusicBrainz release of an album DJINN looked up. */
  editorAlbumReleases: (albumId: number) =>
    get<{ known: boolean; releases: ReleaseHit[] }>(`/editor/releases?album_id=${albumId}`),
  /** The album lookups' sources in the admin's order (Admin > Library >
   * Online Info > Album Info Sources), each switched on or off and ready or not. */
  editorLookupOrder: () => get<LookupSource[]>('/editor/lookup-order'),
  editorReleaseSearch: (source: ReleaseSource, artist: string, album: string) =>
    get<ReleaseHit[]>(
      `/editor/release-search?source=${source}&artist=${encodeURIComponent(artist)}&album=${encodeURIComponent(album)}`,
    ),
  /** A release's tracks, with these songs (or, `staged`, files waiting in
   * an import) matched to them by title. */
  editorRelease: (source: ReleaseSource, id: string, songIds: number[], staged = false) =>
    get<{ release: Release; matched: { id: number; track: number }[] }>(
      `/editor/release?source=${source}&id=${encodeURIComponent(id)}&ids=${songIds.join(',')}${staged ? '&import=true' : ''}`,
    ),
  /** Lyrics for songs: their own, then LRCLIB (`staged`: files waiting in an import). */
  editorLyricsFind: (ids: number[], staged: boolean) =>
    post<EditorLyricsOutcomes>('/editor/lyrics/find', { ids, staged }),
  /** Timed lyrics for songs with words only: LRCLIB's, else the AI times them. */
  editorLyricsTimed: (ids: number[], staged: boolean) =>
    post<EditorLyricsOutcomes>('/editor/lyrics/timed', { ids, staged }),
  /** The AI listener makes lyrics for songs that have none. */
  editorLyricsGenerate: (ids: number[], staged: boolean) =>
    post<EditorLyricsOutcomes>('/editor/lyrics/generate', { ids, staged }),
  /** Lyrics typed or pasted by hand for a library song (empty text clears them). */
  editLyrics: (id: number, text: string) => post<Lyrics | null>('/editor/lyrics/edit', { id, text }),
  /** Writes a song's current lyrics into the song file (editable folders only). */
  lyricsToFile: (id: number) => post<{ batch: number }>('/editor/lyrics/to-file', { id }),
  /** Songs looked up by their sound (AcoustID, then MusicBrainz). */
  editorIdentify: (ids: number[], staged: boolean) => post<EditorHeard[]>('/editor/identify', { ids, staged }),
  /** Albums brought into the editor to work on before they go into the library. */
  editorImports: () => get<EditorImport[]>('/editor/imports'),
  editorImportStart: () => post<{ batch: number }>('/editor/imports'),
  /** One song file into an import; it must play. */
  editorImportUpload: async (batch: number, file: File) => {
    const res = await fetch(`/api/editor/imports/${batch}/files?name=${encodeURIComponent(file.name)}`, {
      method: 'POST',
      body: file,
    })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
    return data as { id: number }
  },
  editorImportSongs: (batch: number) =>
    get<{ total: number; editable: boolean; songs: EditorSong[] }>(`/editor/imports/${batch}/songs`),
  /** Where these songs' lyrics and AI work stand (library songs, or an import's files). */
  editorAiStatus: (ids: number[], imported: boolean) =>
    post<{ id: number; lyrics: number; ai_job: string | null }[]>(
      imported ? '/editor/imports/ai-status' : '/editor/ai-status',
      { ids },
    ),
  /** The grid's changes, written into the waiting files. */
  editorImportApply: (changes: EditorChange[]) => post<EditorApplied>('/editor/imports/apply', { changes }),
  editorImportCover: async (ids: number[], file: File | null) => {
    const query = `ids=${ids.join(',')}${file ? '' : '&remove=true'}`
    const res = await fetch(`/api/editor/imports/cover?${query}`, { method: 'POST', body: file ?? new Blob([]) })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? t('api.failed', { status: res.status }))
    return data as EditorApplied
  },
  /** Moves an import's files into a library folder, placed by `pattern`. */
  editorImportAdd: (
    batch: number,
    folder: string,
    pattern: string,
    preview: boolean,
    ids: number[] = [],
    changes: EditorChange[] = [],
  ) =>
    post<{ files: EditorRenamed[]; batch: number | null }>(`/editor/imports/${batch}/add`, {
      folder,
      pattern,
      preview,
      ids,
      changes,
    }),
  editorImportThrowAway: (batch: number) => del<EditorApplied>(`/editor/imports/${batch}`),
  editorImportDropFile: (id: number) => del<EditorApplied>(`/editor/imports/files/${id}`),
  /** Where a release's cover is served from (through DJINN). */
  editorReleaseCover: (source: ReleaseSource, id: string) =>
    `/api/editor/release-cover?source=${source}&id=${encodeURIComponent(id)}`,
  editableFolders: () => get<EditableFolder[]>('/library/editable'),
  setFolderEditable: (path: string, editable: boolean) => put<void>('/library/editable', { path, editable }),
  startLibraryCompare: () => post<void>('/library/compare'),
  protectedStatus: () => get<ProtectedStatus>('/protected'),
  protectedEnter: (password: string, code: string) => post<void>('/protected/enter', { password, code }),
  protectedConfirm: (password: string, code: string) => post<void>('/protected/confirm', { password, code }),
  protectedLeave: () => post<void>('/protected/leave'),
  lockedAccounts: () => get<number[]>('/protected/locked'),
  unlockAccount: (id: number) => post<void>(`/users/${id}/unlock`),
  dismissRecovery: () => post<void>('/protected/recovery/dismiss'),
  setProtectedLevel: (level: ProtectedLevel, password: string, code: string, confirm: string) =>
    put<void>('/protected/level', { level, password, code, confirm }),
  auditPage: (offset: number) => get<{ entries: AuditEntry[]; total: number }>(`/protected/audit?offset=${offset}&limit=50`),
  setAudit: (enabled: boolean) => put<void>('/protected/audit', { enabled }),
  purgeAudit: () => del<{ removed: number }>('/protected/audit'),
  blockLyrics: (trackId: number, reason?: string) => post<void>(`/lyrics/${trackId}/block`, { reason }),
  /** Marks songs as having no words to sing (or not); how many changed. */
  setNoWords: (ids: number[], no_words: boolean) => put<{ songs: number }>('/lyrics/no-words', { ids, no_words }),
  allowAllLyrics: () => del<void>('/lyrics/blocks'),
  lyricsImport: () => get<LyricsImportStatus>('/lyrics/import'),
  dismissLyricsImport: () => post<void>('/lyrics/import/dismiss'),
  /** Sends one zip of lyrics files; it's imported in the background. */
  async importLyrics(file: File, replace: boolean, unasked: boolean, replaceOther: boolean): Promise<void> {
    const query = new URLSearchParams({
      name: file.name,
      replace: String(replace),
      unasked: String(unasked),
      replace_other: String(replaceOther),
    })
    const res = await fetch(`/api/lyrics/import?${query}`, { method: 'POST', body: file })
    const data = res.ok ? null : await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
  },
  rooms: () => get<RoomList>('/rooms'),
  roomPeople: () => get<{ count: number }>('/me/room/people'),
  chooseRoom: (roomId: number) => put<void>('/me/room', { room_id: roomId }),
  createRoom: (name: string) => post<Room>('/rooms', { name }),
  renameRoom: (id: number, name: string) => patch<void>(`/rooms/${id}`, { name }),
  deleteRoom: (id: number) => del<void>(`/rooms/${id}`),
  linkRoom: (id: number, to: number | null) => put<void>(`/rooms/${id}/link`, { to }),
  placeOutput: (id: number, roomId: number) => put<void>(`/outputs/${id}/room`, { room_id: roomId }),
  setNodeRoom: (id: number, roomId: number) => patch<void>(`/nodes/${id}`, { room_id: roomId }),
  roomRules: (id: number) => get<{ max_queue: number; per_user_limit: number; skip_votes: number }>(`/rooms/${id}/rules`),
  setRoomRules: (id: number, rules: { max_queue: number; per_user_limit: number; skip_votes: number }) =>
    put<void>(`/rooms/${id}/rules`, rules),
  roomQuiet: (id: number) => get<{ follow_main: boolean; takeover: 'now' | 'after_song' }>(`/rooms/${id}/quiet`),
  setRoomQuiet: (id: number, rules: { follow_main: boolean; takeover: 'now' | 'after_song' }) =>
    put<void>(`/rooms/${id}/quiet`, rules),
  /** A one-time link that opens a node's own page, ready to manage it. */
  nodeManageLink: (id: number) => post<{ url: string }>(`/nodes/${id}/manage`),
  playSyncTone: (id: number) => post<void>(`/rooms/${id}/sync-tone`),
  roomTiming: (id: number) => get<RoomTiming>(`/rooms/${id}/timing`),
  /** Moves one speaker later (+ms) or earlier (-ms). */
  nudgeTiming: (id: number, kind: TimingSpeaker['kind'], speaker: number, output: number, ms: number) =>
    post<RoomTiming>(`/rooms/${id}/timing`, { kind, id: speaker, output, ms }),
  nodes: () => get<NodeList>('/nodes'),
  links: () => get<LinkList>('/links'),
  setLinkJoining: (joinOpen: boolean) => put<void>('/links/settings', { join_open: joinOpen }),
  /** Kilobits a second for every linked server together; 0 for no limit. */
  setLinkUpload: (kbps: number) => put<void>('/links/upload', { kbps }),
  linkCopies: () => get<CopySettingsAnswer>('/links/copies'),
  saveLinkCopies: (settings: CopySettings) => put<void>('/links/copies', settings),
  previewLinkCopies: (patterns: CopyPatterns) => post<{ title: string; path: string }[]>('/links/copies/preview', patterns),
  /** Lets a linked server keep copies of this server's music, for `leaseHours` once it can't be reached (null: no end). */
  setLinkCopiesAllowed: (id: number, allowed: boolean, leaseHours: number | null) =>
    put<void>(`/links/${id}/copies`, { allowed, lease_hours: leaseHours }),
  setLinkKeep: (id: number, keep: LinkKeep) => put<void>(`/links/${id}/keep`, { keep }),
  linkKeepSize: (id: number, keep: LinkKeep) =>
    get<{ songs: number; bytes: number; free: number | null }>(`/links/${id}/keep-size?keep=${keep}`),
  keepChoice: (kind: 'artist' | 'album', id: number) => get<{ linked: boolean; chosen: boolean }>(`/library/keep/${kind}/${id}`),
  setKeepChoice: (kind: 'artist' | 'album', id: number, chosen: boolean) =>
    put<void>(`/library/keep/${kind}/${id}`, { chosen }),
  /** Asks another server to link, sharing `folders` with it. */
  askLink: (address: string, password: string, folders: string[]) =>
    post<LinkedServer>('/links', { address, password, folders }),
  acceptLink: (id: number, password: string, folders: string[]) =>
    post<void>(`/links/${id}/accept`, { password, folders }),
  setLinkShared: (id: number, folders: string[]) => put<void>(`/links/${id}/shared`, { folders }),
  /** Ends a link, declines or takes back a request, or forgets a declined one. */
  removeLink: (id: number) => del<void>(`/links/${id}`),
  /** What a room's screens show unless a node has its own choice. */
  roomScreen: (room: number) => get<{ screen: string }>(`/rooms/${room}/screen`),
  setRoomScreen: (room: number, screen: string) => put<void>(`/rooms/${room}/screen`, { screen }),
  setNodeJoining: (joinOpen: boolean) => put<void>('/nodes/settings', { join_open: joinOpen }),
  acceptNode: (id: number, password: string) => post<void>(`/nodes/${id}/accept`, { password }),
  renameNode: (id: number, name: string) => patch<void>(`/nodes/${id}`, { name }),
  setNodeAi: (id: number, help: boolean, model: string | null) =>
    patch<void>(`/nodes/${id}`, { ai_help: help, ai_model: model ?? '' }),
  removeNode: (id: number) => del<void>(`/nodes/${id}`),
  setNodeAudio: (id: number, audio: NodeAudio) => put<void>(`/nodes/${id}/audio`, audio),
  /** What node screens draw, for the whole house. */
  visuals: () => get<Visuals>('/visuals'),
  setVisuals: (visuals: Visuals) => put<Visuals>('/visuals', visuals),
  /** The house's default language ('' for each device's own). */
  language: () => get<{ default: string }>('/language'),
  setLanguage: (code: string) => put<{ default: string }>('/language', { default: code }),
  artists: (sort: ArtistSort, offset: number) => get<Page<ArtistSummary>>(`/artists?sort=${sort}&offset=${offset}`),
  albums: (sort: AlbumSort, filter: AlbumFilter, offset: number) => get<Page<Album>>(`/albums?sort=${sort}&filter=${filter}&offset=${offset}`),
  /** Where each letter (or year) starts in a list, for the jump strip. */
  artistJumps: (sort: ArtistSort) => get<Jump[]>(`/artists/jumps?sort=${sort}`),
  albumJumps: (sort: AlbumSort, filter: AlbumFilter) => get<Jump[]>(`/albums/jumps?sort=${sort}&filter=${filter}`),
  trackJumps: (sort: TrackSort, lyrics: LyricsFilter = 'all', from = '') =>
    get<Jump[]>(`/tracks/jumps?sort=${sort}&lyrics=${lyrics}${from ? `&from=${encodeURIComponent(from)}` : ''}`),
  playWild: () => post<void>('/playlists/wild/play'),
  builtInLists: () => get<BuiltInListItem[]>('/playlists/built-in'),
  builtInSongs: (list: BuiltIn) => get<BuiltInSongs>(`/playlists/built-in/${list}`),
  playBuiltIn: (list: BuiltIn) => post<void>(`/playlists/built-in/${list}/play`),
  playRadio: (seed: RadioSeed) => post<void>('/playlists/radio/play', seed),
  trackTags: (id: number) => get<TrackTags>(`/tracks/${id}/tags`),
  /** Takes a "Sounds like" genre off a song; it stays off when the AI listens again. */
  removeStyle: (id: number, genre: string) => del<void>(`/tracks/${id}/styles/${encodeURIComponent(genre)}`),
  restoreStyle: (id: number, genre: string) => put<void>(`/tracks/${id}/styles/${encodeURIComponent(genre)}`, {}),
  genre: (name: string) => get<GenrePage>(`/genres/${encodeURIComponent(name)}`),
  genreSongs: (name: string, offset: number) =>
    get<Page<Track>>(`/genres/${encodeURIComponent(name)}/songs?offset=${offset}`),
  genreArtists: (name: string, offset: number) =>
    get<Page<ArtistSummary>>(`/genres/${encodeURIComponent(name)}/artists?offset=${offset}`),
  genres: (top?: number, lines?: number) =>
    get<GenreMap>(top && lines ? `/genres?top=${top}&lines=${lines}` : '/genres'),
  playlistFromSongs: (name: string, trackIds: number[]) =>
    post<PlaylistSummary>('/playlists/from-songs', { name, track_ids: trackIds }),
  /** `from` (admins): `here` for this library's own songs, or a linked server's id. */
  tracks: (sort: TrackSort, offset: number, lyrics: LyricsFilter = 'all', from = '') =>
    get<Page<Track>>(
      `/tracks?sort=${sort}&offset=${offset}&lyrics=${lyrics}${from ? `&from=${encodeURIComponent(from)}` : ''}`,
    ),
  track: (id: number) => get<Track>(`/tracks/${id}`),
  similarTracks: (id: number) =>
    get<{ tracks: Track[]; analyzed: boolean; analysis_on: boolean }>(`/tracks/${id}/similar`),
  similarArtists: (id: number) => get<ArtistSummary[]>(`/artists/${id}/similar`),
  album: (id: number) => get<AlbumDetail>(`/albums/${id}`),
  artist: (id: number) => get<ArtistDetail>(`/artists/${id}`),
  /** Cover art; `size` (pixels) asks for a thumbnail. */
  /** Slideshow pictures; the first request for an artist fetches them, which takes a few seconds. */
  artistPictures: (id: number) => get<ArtistPicture[]>(`/artists/${id}/pictures`),
  manageArtistPictures: (id: number) => get<ArtistPicture[]>(`/artists/${id}/pictures/manage`),
  searchUnsplash: (id: number) => get<UnsplashChoice[]>(`/artists/${id}/pictures/unsplash`),
  addUnsplashPicture: (id: number, photoId: string) => post<ArtistPicture[]>(`/artists/${id}/pictures/unsplash`, { photo_id: photoId }),
  uploadArtistPicture: async (id: number, file: File, credit: string, creditUrl: string) => {
    const query = new URLSearchParams({ credit, credit_url: creditUrl })
    const res = await fetch(`/api/artists/${id}/pictures?${query}`, { method: 'POST', body: file })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
    return data as ArtistPicture[]
  },
  removeArtistPicture: (id: number, hash: string) => del<ArtistPicture[]>(`/artists/${id}/pictures/${hash}`),
  orderArtistPictures: (id: number, hashes: string[]) => put<ArtistPicture[]>(`/artists/${id}/pictures/order`, hashes),
  recheckArtistPictures: (id: number) => post<ArtistPicture[]>(`/artists/${id}/pictures/recheck`),
  artCacheStatus: () => get<ArtCacheStatus>('/library/art-cache'),
  artUrl: (hash: string, size?: number) => `/api/art/${hash}${size ? `?size=${size}` : ''}`,

  queue: () => get<QueueItem[]>('/queue'),
  addRequest: (trackId: number) =>
    post<QueueItem & { outcome: 'added' | 'backed' }>('/queue', { track_id: trackId }),
  skipVote: () => post<{ skipped: boolean }>('/player/skip-vote'),
  mood: () => get<MoodState>('/mood'),
  nudgeMood: (value: number) => put<MoodState>('/mood', { value }),
  saveMoodSettings: (settings: { on: boolean; strength: number }) => put<void>('/party/mood', settings),
  partySchedule: (room: number) => get<PartySchedule>(`/party/schedule?room=${room}`),
  savePartySchedule: (room: number, schedule: PartySchedule) =>
    put<void>(`/party/schedule?room=${room}`, { on: schedule.on, rules: schedule.rules }),
  /** The live stream for Play here; null when the host turned it off. */
  listen: () => get<{ url: string | null }>('/listen'),
  discover: () => get<Discover>('/discover'),
  appearance: () => get<{ background: string; strength: number }>('/appearance'),
  saveAppearance: (value: { background: string; strength: number }) =>
    put<{ background: string; strength: number }>('/appearance', value),
  /** Sets the picture behind the pages from an image file. */
  uploadBackground: async (file: File) => {
    const res = await fetch('/api/appearance/image', { method: 'POST', body: file })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
    return data as { background: string; strength: number }
  },
  removeBackground: () => del<{ background: string; strength: number }>('/appearance/image'),
  trackEdit: (id: number) => get<TrackEdit>(`/tracks/${id}/edit`),
  editTracks: (change: TagChange) => put<void>('/tracks/edit', change),
  /** Renames an artist on all their songs and sets the genres of the songs
   * they lead; answers where the artist is now. */
  editArtist: (id: number, change: { name?: string | null; genre?: string | null }) =>
    put<{ id: number }>(`/artists/${id}/edit`, change),
  removeRequest: (id: number) => del<void>(`/queue/${id}`),
  queueAll: (kind: EntryKind, refId: number) =>
    post<{ added: number }>('/queue/all', { kind, ref_id: refId }),
  moveRequest: (id: number, position: number) => patch<void>(`/queue/${id}`, { position }),

  nowPlaying: () =>
    get<NowPlaying & { player: PlayerState; output: OutputStatus }>('/now-playing'),
  play: () => post<void>('/player/play'),
  pause: () => post<void>('/player/pause'),
  skip: () => post<void>('/player/skip'),
  /** Plays the song again from its start. */
  startOver: () => post<void>('/player/restart'),
  /** Skips and counts it against the song, so the mix plays it less. */
  skipLess: () => post<void>('/player/skip?less=1'),
  /** Every room: the music stops, request queues empty, the auto mix goes off. */
  endParty: () => post<void>('/party/end'),
  setVolume: (volume: number) => put<void>('/player/volume', { volume }),
  setCrossfade: (secs: number) => put<void>('/player/crossfade', { secs }),

  playlists: () => get<PlaylistListItem[]>('/playlists'),
  playlist: (id: number) => get<PlaylistDetail>(`/playlists/${id}`),
  createPlaylist: (name: string) => post<PlaylistSummary>('/playlists', { name }),
  importPlaylist: (text: string, filename?: string, name?: string) =>
    post<ImportResult>('/playlists/import', { text, filename, name: name?.trim() || undefined }),
  youtubeKey: () => get<{ has_key: boolean }>('/playlists/youtube-key'),
  setYoutubeKey: (key: string) => put<void>('/playlists/youtube-key', { key }),
  /** The Spotify developer app for album lookups (the secret is never sent back). */
  spotify: () => get<{ client_id: string | null; has_secret: boolean }>('/spotify'),
  setSpotify: (clientId: string, clientSecret: string) =>
    put<void>('/spotify', { client_id: clientId, client_secret: clientSecret }),
  /** Where genres come from (Admin > Library) and Clear and rebuild genres. */
  genreSources: () => get<import('./types').GenreSources>('/genre-sources'),
  saveGenreSources: (body: { sources?: import('./types').GenreSourceSetting[]; discogs_token?: string; musicbrainz_contact?: string; on?: boolean }) =>
    put<void>('/genre-sources', body),
  genreWords: () => get<import('./types').GenreWords>('/genre-sources/words'),
  setGenreWord: (word: string, genre: string | null) => put<void>('/genre-sources/words', { word, genre }),
  checkGenres: (text: string) =>
    get<import('./types').GenreCheck[]>(`/genre-sources/check?text=${encodeURIComponent(text)}`),
  genreWordAlbums: (word: string) =>
    get<import('./types').WordAlbum[]>(`/genre-sources/words/albums?word=${encodeURIComponent(word)}`),
  genreLookupNow: () => post<void>('/genre-sources/lookup'),
  rebuildGenres: () => post<void>('/genre-sources/rebuild'),
  fillFromTags: () => get<{ genre: boolean }>('/library/fill-from-tags'),
  setFillFromTags: (body: { genre: boolean }) => put<void>('/library/fill-from-tags', body),
  /** Writing DJINN's genres into the song files. */
  genreFiles: () => get<import('./types').GenreFiles>('/genre-sources/files'),
  writeGenreFiles: () => post<void>('/genre-sources/files'),
  stopGenreFiles: () => del<void>('/genre-sources/files'),
  checkPlaylist: (id: number) => post<void>(`/playlists/${id}/check`),
  playlistCheck: () => get<PlaylistCheck | null>('/playlists/check'),
  shareTargets: () => get<ShareTarget[]>('/playlists/share-targets'),
  playlistShares: (id: number) => get<ShareTarget[]>(`/playlists/${id}/shares`),
  sharePlaylist: (id: number, user: number) => put<void>(`/playlists/${id}/shares/${user}`, {}),
  unsharePlaylist: (id: number, user: number) => del<void>(`/playlists/${id}/shares/${user}`),
  updatePlaylist: (id: number, changes: { name?: string; shuffle?: boolean; shared?: boolean }) =>
    patch<void>(`/playlists/${id}`, changes),
  deletePlaylist: (id: number) => del<void>(`/playlists/${id}`),
  addToPlaylist: (id: number, kind: EntryKind, refId: number) =>
    post<PlaylistEntry>(`/playlists/${id}/entries`, { kind, ref_id: refId }),
  removeFromPlaylist: (id: number, entryId: number) => del<void>(`/playlists/${id}/entries/${entryId}`),
  movePlaylistEntry: (id: number, entryId: number, position: number) =>
    patch<void>(`/playlists/${id}/entries/${entryId}`, { position }),
  playPlaylist: (id: number, fromTrackId?: number) =>
    post<void>(`/playlists/${id}/play`, { from_track_id: fromTrackId ?? null }),
  stopPlaylist: () => post<void>('/playlists/stop'),

  libraryRoots: () => get<LibraryRoot[]>('/library/roots'),
  addLibraryRoot: (path: string) => post<LibraryRoot[]>('/library/roots', { path }),
  removeLibraryRoot: (path: string) => request<LibraryRoot[]>('DELETE', '/library/roots', { path }),
  /** Checks an uploaded backup and keeps it until the restore starts. */
  uploadBackup: async (file: File) => {
    const res = await fetch('/api/backup/restore', { method: 'POST', body: file })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
    return data as UploadedBackup
  },
  cancelRestore: () => del<void>('/backup/restore'),
  /** Each of the backup's music folders, with where it is on this computer. */
  startRestore: (moves: [string, string][]) => post<void>('/backup/restore/start', { moves }),
  browseFolders: (path?: string) =>
    get<FolderListing>(path === undefined ? '/fs/dirs' : `/fs/dirs?path=${encodeURIComponent(path)}`),
  lookUpArtistInfo: (force = false) => post<StartResponse>('/library/artist-info', { force }),

  users: () => get<User[]>('/users'),
  createUser: (username: string, password: string, role: Role, role_id: number) =>
    post<User>('/users', { username, password, role, role_id }),
  deleteUser: (id: number) => del<void>(`/users/${id}`),
  updateUser: (
    id: number,
    changes: { username?: string; unlimited?: boolean; role?: Role; role_id?: number; status?: AccountStatus; password?: string },
  ) => patch<void>(`/users/${id}`, changes),
  roles: () => get<AccountRole[]>('/roles'),
  createRole: (role: Omit<AccountRole, 'id' | 'builtin' | 'accounts'>) => post<AccountRole>('/roles', role),
  updateRole: (id: number, role: Omit<AccountRole, 'id' | 'builtin' | 'accounts'>) =>
    put<AccountRole>(`/roles/${id}`, role),
  deleteRole: (id: number) => del<void>(`/roles/${id}`),
  signupSettings: () => get<SignupSettings>('/signup'),
  saveSignupSettings: (settings: SignupSettings) => put<SignupSettings>('/signup', settings),
  invites: () => get<Invite[]>('/invites'),
  createInvite: (invite: { role_id: number; note: string; uses: number | null; days: number | null }) =>
    post<Invite & { token: string }>('/invites', invite),
  deleteInvite: (id: number) => del<void>(`/invites/${id}`),
  userDevices: (id: number) => get<Device[]>(`/users/${id}/sessions`),
  signOutUserDevice: (id: number, device: number) => del<void>(`/users/${id}/sessions/${device}`),
  signOutUserEverywhere: (id: number) => del<void>(`/users/${id}/sessions`),
  guests: () => get<GuestSummary[]>('/guests'),
  requestLog: (limit = 100) => get<RequestLogEntry[]>(`/requests/log?limit=${limit}`),
  clearRequestLog: () => del<void>('/requests/log'),

  settings: () => get<Settings>('/settings'),
  saveSettings: (settings: Settings) => put<Settings>('/settings', settings),
  smartPlay: () => get<SmartPlay>('/party'),
  saveSmartPlay: (settings: SmartPlaySettings) => put<void>('/party/settings', settings),
  goTaste: () => get<GoTaste>('/party/go-taste'),
  saveGoTaste: (taste: GoTaste) => put<GoTaste>('/party/go-taste', taste),
  createPartyStyle: (name: string) => post<PartyStyle>('/party/styles', { name }),
  renamePartyStyle: (id: number, name: string) => patch<void>(`/party/styles/${id}`, { name }),
  deletePartyStyle: (id: number) => del<void>(`/party/styles/${id}`),
  partyMode: (id: number) => get<ModeDetail>(`/party/modes/${id}`),
  startPartyMode: (id: number) => post<void>(`/party/modes/${id}/start`),
  stopPartyMode: () => post<void>('/party/modes/stop'),
  setModeLean: (id: number, lean_share: number) => put<void>(`/party/modes/${id}`, { lean_share }),
  changeModeRules: (id: number, add: ModeRule[], remove: ModeRule[]) =>
    post<NamedModeRule[]>(`/party/modes/${id}/rules`, { add, remove }),
  previewPartyMode: (id: number, count: number, keep: number[]) =>
    post<ModePreview>(`/party/modes/${id}/preview`, { count, keep }),
  findForMode: (q: string) => get<ModeFound>(`/party/modes/find?q=${encodeURIComponent(q)}`),
  genreKinds: (name: string) => get<GenreKinds>(`/party/modes/genre?name=${encodeURIComponent(name)}`),
  clearPartyStyle: (id: number) => post<void>(`/party/styles/${id}/clear`),
  partyLearned: (id: number) => get<Learned>(`/party/styles/${id}/learned`),
  outputs: () => get<OutputList>('/outputs'),
  audioDevices: () => get<AudioDevice[]>('/outputs/devices'),
  addOutput: (device_id: string, label: string) => post<OutputConfig>('/outputs', { device_id, label }),
  updateOutput: (o: OutputConfig) =>
    put<OutputConfig>(`/outputs/${o.id}`, {
      enabled: o.enabled,
      volume_trim: o.volume_trim,
      delay_ms: o.delay_ms,
      label: o.label,
    }),
  removeOutput: (id: number) => del<void>(`/outputs/${id}`),
  replayGain: () => get<ReplayGainSettings>('/audio/replaygain'),
  equalizer: () => get<EqualizerSettings>('/audio/equalizer'),
  identify: () => get<IdentifyStatus & { found: IdentificationRow[] }>('/identify'),
  startIdentify: () => post<void>('/identify/start'),
  stopIdentify: () => post<void>('/identify/stop'),
  about: () => get<About>('/about'),
  systemStatus: () => get<SystemStatus>('/system/status'),
  changedSettings: () => get<string[]>('/settings/changed'),
  systemPorts: () => get<ServerPorts>('/system/ports'),
  saveSystemPorts: (ports: { party_port: number; go_port: number }) => put<ServerPorts>('/system/ports', ports),
  systemLog: (level: string, q: string) =>
    get<{ lines: string[] }>(`/system/log?level=${level}&q=${encodeURIComponent(q)}`),
  logSettings: () => get<LogSettings>('/system/log/settings'),
  saveLogSettings: (settings: SaveLogSettings) => put<LogSettings>('/system/log/settings', settings),
  logFiles: () => get<string[]>('/system/log/files'),
  restart: () => post<void>('/system/restart'),
  quit: () => post<void>('/system/quit'),
  systemReset: (what: SystemReset) => post<{ restarting: boolean }>('/system/reset', { what }),
  checkForUpdate: () => post<About>('/update/check'),
  installUpdate: () => post<void>('/update/install'),
  reinstallUpdate: () => post<void>('/update/reinstall'),
  setUpdateSettings: (s: { check_updates: boolean; auto_update: boolean; nightly: boolean }) =>
    put<void>('/update/settings', s),
  applyIdentified: (trackIds: number[]) => post<void>('/identify/apply', { track_ids: trackIds }),
  dismissIdentified: (trackIds: number[]) => post<void>('/identify/dismiss', { track_ids: trackIds }),
  ai: () => get<AiStatus>('/ai'),
  setAi: (enabled: boolean) => put<AiStatus>('/ai', { enabled }),
  downloadAi: () => post<void>('/ai/download'),
  removeAi: () => del<void>('/ai/model'),
  cancelAiDownload: () => post<void>('/ai/download/cancel'),
  stopListening: () => post<void>('/ai/listen/stop'),
  continueListening: () => post<void>('/ai/listen/start'),
  setAiOptions: (options: AiOptions) => put<void>('/ai/options', options),
  cancelReaderDownload: () => post<void>('/ai/reader/download/cancel'),
  setReaderGpu: (enabled: boolean) => put<void>('/ai/reader/gpu', { enabled }),
  downloadGpuPack: () => post<void>('/ai/reader/gpu/download'),
  cancelGpuPack: () => post<void>('/ai/reader/gpu/download/cancel'),
  removeGpuPack: () => del<void>('/ai/reader/gpu'),
  setReader: (enabled: boolean) => put<void>('/ai/reader', { enabled }),
  downloadReader: () => post<void>('/ai/reader/download'),
  removeReader: () => del<void>('/ai/reader/model'),
  casts: () => get<CastList>('/cast'),
  discoverCasts: () => post<CastList>('/cast/discover'),
  startCast: (id: string, mode: 'audio' | 'page') =>
    post<CastList>(`/cast/${encodeURIComponent(id)}/start`, { mode }),
  stopCast: (id: string) => post<CastList>(`/cast/${encodeURIComponent(id)}/stop`),
  stopAllCasts: () => post<void>('/cast/stop-all'),
  newStreamLink: () => post<CastList>('/cast/new-link'),
  clearCastRoom: (id: string) => del<CastList>(`/cast/${encodeURIComponent(id)}/room`),
  setCastRoom: (id: string, roomId: number) =>
    put<CastList>(`/cast/${encodeURIComponent(id)}/room`, { room_id: roomId }),
  setCastVolume: (id: string, level: number) => put<void>(`/cast/${encodeURIComponent(id)}/volume`, { level }),
  saveReplayGain: (mode: ReplayGainMode, preamp_db: number) =>
    put<ReplayGainSettings>('/audio/replaygain', { mode, preamp_db }),
  saveEqualizer: (settings: EqualizerSettings) => put<EqualizerSettings>('/audio/equalizer', settings),

  libraryStatus: () => get<LibraryStatus>('/library/status'),
  openArtFolder: () => post<void>('/library/open-art-folder'),
  rescan: () => post<StartResponse>('/library/rescan'),
  /** `cached`: counts a few minutes old will do (badges), so it rarely counts. */
  libraryProblems: (cached = false) =>
    get<ProblemSummary>(cached ? '/library/problems?cached=true' : '/library/problems'),
  /** Moves or copies every song of these problems into a library folder, keeping their places. */
  quarantine: (kinds: ProblemKind[], to: string, copy: boolean, preview: boolean) =>
    post<QuarantinePlan>('/library/problems/quarantine', { kinds, to, copy, preview }),
  /** Takes junk out of the flagged songs' lyrics tags and .lrc files (all when ids is empty). */
  cleanLyrics: (ids: number[] = []) =>
    post<{ started: boolean }>('/library/problems/clean-lyrics', { ids }),
  /** Fixing lyrics in files: how the run is going, or went. */
  lyricsFiles: () => get<LyricsFiles>('/lyrics/files'),
  stopLyricsFiles: () => del<void>('/lyrics/files'),
  /** Makes lyrics tags and .lrc files agree, or only looks (`preview`). */
  lyricsTags: (ask: LyricsTagsAsk) => post<void>('/lyrics/files/tags', ask),
  /** Loads a report from a DJINN that listened; nothing is changed yet. */
  async loadLyricsReport(file: File): Promise<void> {
    const res = await fetch('/api/lyrics/files/report', { method: 'POST', body: file })
    if (res.ok) return
    const data = await res.json().catch(() => null)
    throw new ApiError(res.status, data?.error ?? `Upload failed (${res.status})`)
  },
  dropLyricsReport: () => del<void>('/lyrics/files/report'),
  applyLyricsReport: (leave: number[]) => post<void>('/lyrics/files/report/apply', { leave }),
  lyricsCleanStatus: () => get<LyricsClean>('/library/problems/clean-lyrics'),
  /** One problem up close: its songs, covers and missing numbers. */
  problemLook: (kind: ProblemKind, item: ProblemItem, names: string[]) => {
    const ask = new URLSearchParams()
    if (item.track_id !== null) ask.set('track', String(item.track_id))
    else if (item.album_id !== null) ask.set('album', String(item.album_id))
    if (item.other_id !== null) ask.set('other', String(item.other_id))
    if (names.length) ask.set('names', names.join('\n'))
    return get<ProblemLook>(`/library/problems/${kind}/look?${ask}`)
  },
  /** A row that's fine as it is isn't listed any more (or is again). */
  setProblemFine: (kind: ProblemKind, key: string, fine: boolean) =>
    put<void>(`/library/problems/${kind}/fine`, { key, fine }),
  forgetProblemsFine: (kind: ProblemKind) => del<void>(`/library/problems/${kind}/fine`),
  lyricsVerify: () => get<LyricsVerify>('/lyrics/verify'),
  setLyricsVerify: (s: { on: boolean; all: boolean; part?: number }) => put<void>('/lyrics/verify', s),
  /** Has the listener check these songs' lyrics next. */
  checkLyrics: (ids: number[]) => post<{ songs: number }>('/lyrics/verify/songs', { ids }),
  lyricsCheck: (id: number) => get<LyricsCheck | null>(`/lyrics/verify/song/${id}`),
  reviewLyrics: (id: number, said: 'right' | 'wrong' | null) => put<void>(`/lyrics/verify/song/${id}`, { said }),
  libraryProblemList: (kind: ProblemKind, offset = 0) =>
    get<ProblemItem[]>(`/library/problems/${kind}?offset=${offset}&limit=100`),
  setDuplicatesAcrossAlbums: (acrossAlbums: boolean) =>
    put<void>('/library/duplicates/settings', { across_albums: acrossAlbums }),
  duplicates: (offset = 0) => get<DuplicateListing>(`/library/duplicates?offset=${offset}`),
  notDuplicates: (ids: number[]) => post<void>('/library/duplicates/dismiss', { ids }),
  reportSong: (id: number, reason: string, note?: string) => post<void>(`/tracks/${id}/report`, { reason, note }),
  clearSongReports: (trackId: number) => del<void>(`/library/reports/${trackId}`),
  scheduledCheck: () => get<ScheduledCheck>('/library/scheduled'),
  saveScheduledCheck: (on: boolean, hour: number) => put<ScheduledCheck>('/library/scheduled', { on, hour }),
  wishesEnabled: () => get<boolean>('/wishes/enabled'),
  addWish: (artist: string, title: string) => post<number>('/wishes', { artist, title }),
  wishes: (status: 'open' | 'got' | 'ignored') => get<Wish[]>(`/wishes?status=${status}`),
  setWish: (id: number, status: 'open' | 'got' | 'ignored') => put<void>(`/wishes/${id}`, { status }),
  deleteWish: (id: number) => del<void>(`/wishes/${id}`),
  searchHistory: (since: number, nothingFound: boolean) =>
    get<SearchHistory>(`/stats/searches?since=${since}&nothing_found=${nothingFound}`),
  clearSearchHistory: () => del<void>('/stats/searches'),
  stats: (filter: StatsFilter) => get<Stats>(`/stats?${statsQuery(filter)}`),
  recap: () => get<Stats | null>('/stats/recap'),
  historyCounts: (filter: StatsFilter) => get<HistoryCounts>(`/stats/clear?${statsQuery(filter)}`),
  clearHistory: (filter: StatsFilter) => post<HistoryCounts>('/stats/clear', filter),
  likeIds: () => get<LikedIds>('/likes/ids'),
  liked: () => get<Liked>('/likes'),
  setGenreLike: (name: string, on: boolean) =>
    on
      ? put<void>(`/genre-likes/${encodeURIComponent(name)}`, {})
      : del<void>(`/genre-likes/${encodeURIComponent(name)}`),
  setLike: (kind: LikeKind, id: number, on: boolean) =>
    on ? put<void>(`/likes/${kind}/${id}`, {}) : del<void>(`/likes/${kind}/${id}`),
  artistSongs: (id: number, offset = 0, limit = 100) =>
    get<{ total: number; tracks: Track[] }>(`/artists/${id}/songs?offset=${offset}&limit=${limit}`),
  hideLibraryProblems: (kinds: ProblemKind[]) => put<{ kinds: ProblemKind[] }>('/library/problems/hidden', { kinds }),
}
