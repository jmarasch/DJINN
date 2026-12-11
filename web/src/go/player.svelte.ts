import { t } from '../lib/i18n.svelte'
// DJINN GO's player. Songs come as their original files and this device
// plays them. Two audio elements take turns: while one plays, the next
// song loads in the other, so albums run on with hardly a gap.
//
// Songs you line up (Play next, or a tap when taps do that) wait
// right after the song playing, ahead of the rest of the queue: the album,
// playlist or radio carries on after them, the way requests go before the
// party's auto mix.

import { SvelteSet } from 'svelte/reactivity'
import { attachEqualizer, wakeEqualizer } from './equalizer.svelte'
import { api } from '../lib/api'
import { toast } from '../lib/state.svelte'
import type { BlockKind, GoBlock, GoPrefs, LikeKind, PlayLinks, Track } from '../lib/types'
import { genreKey } from '../lib/format'
import { ui } from './ui.svelte'

export type Repeat = 'off' | 'all' | 'one'

export const player = $state({
  /** In play order (shuffled when shuffle is on). */
  queue: [] as Track[],
  index: -1,
  playing: false,
  /** Seconds. */
  position: 0,
  duration: 0,
  shuffle: false,
  repeat: 'off' as Repeat,
  /** The queue is personal radio or wild play: more songs come as it runs low. */
  radio: false,
  /** The queue is wild play: random songs from the whole library. */
  wild: false,
  downloadUrl: null as string | null,
  loading: false,
  /** Converting is on for this account (learned from play links). */
  canConvert: false,
  /** This device asks for converted MP3s to use less data. */
  saveData: readSaveData(),
})

function readSaveData(): boolean {
  try {
    return localStorage.getItem('go-save-data') === '1'
  } catch {
    return false
  }
}

export function setSaveData(on: boolean) {
  player.saveData = on
  try {
    localStorage.setItem('go-save-data', on ? '1' : '0')
  } catch {
    // Private browsing: it lasts until the page closes.
  }
  preloaded = null
  preloadNext()
}

/** Links for a song: converted when saving data, or when this device
 * can't play the original and converting is available. */
async function linksFor(trackId: number): Promise<PlayLinks> {
  const links = await api.playLinks(trackId, player.saveData)
  player.canConvert = links.can_convert
  if (!links.converted && links.can_convert && !canPlay(links.mime)) {
    return api.playLinks(trackId, true)
  }
  return links
}

/** What you like, for the hearts. */
export const likes = {
  track: new SvelteSet<number>(),
  album: new SvelteSet<number>(),
  artist: new SvelteSet<number>(),
  /** Genre keys (`genreKey`). */
  genre: new SvelteSet<string>(),
}

export async function loadLikes() {
  const [ids, blocked] = await Promise.all([api.goLikedIds(), api.goBlocks().catch(() => [] as GoBlock[])])
  likes.track.clear()
  likes.album.clear()
  likes.artist.clear()
  likes.genre.clear()
  ids.tracks.forEach((id) => likes.track.add(id))
  ids.albums.forEach((id) => likes.album.add(id))
  ids.artists.forEach((id) => likes.artist.add(id))
  ids.genres?.forEach((key) => likes.genre.add(key))
  blocks.clear()
  blocked.forEach((b) => blocks.add(blockId(b.kind, b.ref)))
}

export async function toggleGenreLike(name: string) {
  const key = genreKey(name)
  const on = !likes.genre.has(key)
  if (on) likes.genre.add(key)
  else likes.genre.delete(key)
  try {
    await api.goGenreLike(name, on)
  } catch (e) {
    if (on) likes.genre.delete(key)
    else likes.genre.add(key)
    toast(e instanceof Error ? e.message : t('gp2.save_failed'), true)
  }
}

/** What you asked never to hear in wild play, radio and suggested
 * downloads, as `kind:ref` (a genre by its key). */
export const blocks = new SvelteSet<string>()

export const blockId = (kind: BlockKind, ref: string | number) =>
  `${kind}:${kind === 'genre' ? genreKey(String(ref)) : ref}`

export const isBlocked = (kind: BlockKind, ref: string | number) => blocks.has(blockId(kind, ref))

/** Blocks or unblocks; `ref` is an id, or a genre's name. */
export async function setBlock(kind: BlockKind, ref: string | number, on: boolean) {
  const id = blockId(kind, ref)
  if (on) blocks.add(id)
  else blocks.delete(id)
  try {
    await api.setGoBlock(kind, String(ref), on)
  } catch (e) {
    if (on) blocks.delete(id)
    else blocks.add(id)
    toast(e instanceof Error ? e.message : t('gp2.save_failed'), true)
  }
}

const ASK_KEY = 'djinn.go.ask-before-never'

function readAsk(): boolean {
  try {
    return localStorage.getItem(ASK_KEY) !== 'no'
  } catch {
    return true
  }
}

/** Whether "Never play" asks "Are you sure?" first, on this device. */
export const blockAsk = $state({ on: readAsk() })

export function setBlockAsk(on: boolean) {
  blockAsk.on = on
  try {
    localStorage.setItem(ASK_KEY, on ? 'yes' : 'no')
  } catch {
    // Not remembered.
  }
}

/** Never play this: asks first unless told not to on this device. */
export function askToBlock(kind: BlockKind, ref: string | number, name: string) {
  if (blockAsk.on) ui.blocking = { kind, ref, name }
  else setBlock(kind, ref, true)
}

/** Never play the song playing, its album or its artist again: it stops,
 * everything in the queue that matches goes, and the next song plays. */
export async function neverPlayCurrent(kind: 'track' | 'album' | 'artist') {
  const song = current()
  if (!song) return
  const ref = kind === 'track' ? song.id : kind === 'album' ? song.album_id : song.artist_id
  if (ref === null || ref === undefined) return
  const saved = setBlock(kind, ref, true)
  const matches = (t: Track) =>
    kind === 'track' ? t.id === song.id : kind === 'album' ? t.album_id === ref : t.artist_id === ref
  // Counts against it, like "play less".
  if (heardMs <= 0) heardMs = 1
  report(true)
  decks[active].pause()
  const here = player.index
  for (const t of player.queue) {
    if (matches(t)) {
      added.delete(t)
      addedToEnd.delete(t)
    }
  }
  const before = player.queue.slice(0, here).filter((t) => !matches(t))
  const rest = player.queue.slice(here + 1).filter((t) => !matches(t))
  player.queue = [...before, ...rest]
  unshuffled = unshuffled.filter((t) => !matches(t))
  preloaded = null
  let at = before.length
  if (at >= player.queue.length && player.radio && player.queue.length) {
    // Radio and wild play find more, now without what was just blocked.
    await saved
    await extendRadio()
  }
  if (at >= player.queue.length) at = player.repeat === 'all' && player.queue.length ? 0 : -1
  if (at < 0) {
    stop()
    return
  }
  player.index = at
  start(at)
}

export async function toggleLike(kind: LikeKind, id: number) {
  const set = likes[kind]
  const on = !set.has(id)
  if (on) set.add(id)
  else set.delete(id)
  try {
    await api.goLike(kind, id, on)
  } catch (e) {
    if (on) set.delete(id)
    else set.add(id)
    toast(e instanceof Error ? e.message : t('gp2.save_failed'), true)
  }
}

export const current = () => (player.index >= 0 ? player.queue[player.index] ?? null : null)

/** Milliseconds into the song playing, read straight from the audio (for
 * lyrics, which need more than the few updates a second `position` gets). */
export const livePosition = () => decks[active].currentTime * 1000

const decks = [new Audio(), new Audio()]
attachEqualizer(decks)
let active = 0
/** The next song, already loading in the other deck. */
let preloaded: { trackId: number; links: PlayLinks } | null = null
/** Play order before shuffling, to put back (without songs you added). */
let unshuffled: Track[] = []
/** Songs you added that haven't played yet. Each is its own copy, so the
 * same song elsewhere in the queue isn't mistaken for it. */
const added = new SvelteSet<Track>()

/** Songs you sent to the end of the queue that haven't played yet, only so
 * Up next can say so: unlike `added`, they keep no special place. */
const addedToEnd = new SvelteSet<Track>()

/** You added this song and it hasn't played yet. */
export const isAdded = (track: Track) => added.has(track) || addedToEnd.has(track)

/** Where the next song you add goes: after the song playing and the ones
 * you added before. */
function addSpot(): number {
  let at = player.index + 1
  while (at < player.queue.length && added.has(player.queue[at])) at++
  return at
}

/** Your GO preferences, from your account. */
export const prefs = $state<GoPrefs>({ tap: 'play', radio_wander: 'some' })

export async function loadPrefs() {
  Object.assign(prefs, await api.goPrefs())
}

export async function setRadioWander(wander: GoPrefs['radio_wander']) {
  const before = prefs.radio_wander
  prefs.radio_wander = wander
  try {
    await api.setGoPrefs({ radio_wander: wander })
  } catch (e) {
    prefs.radio_wander = before
    toast(e instanceof Error ? e.message : t('gp2.save_failed'), true)
  }
}

export async function setTap(tap: GoPrefs['tap']) {
  const before = prefs.tap
  prefs.tap = tap
  try {
    await api.setGoPrefs({ ...prefs })
  } catch (e) {
    prefs.tap = before
    toast(e instanceof Error ? e.message : t('gp2.save_failed'), true)
  }
}
/** How far the current song got, for history. */
let heardMs = 0
let lastSave = 0
/** Seconds to seek to once the current song loads (carrying on). */
let startAt = 0
/** Ignores events from a deck after it's been swapped out. */
let generation = 0

for (const deck of decks) {
  deck.preload = 'auto'
  deck.addEventListener('timeupdate', () => {
    if (deck !== decks[active]) return
    player.position = deck.currentTime
    heardMs = Math.max(heardMs, deck.currentTime * 1000)
    if (player.playing && Date.now() - lastSave > 15_000) saveResume()
    updatePositionState()
  })
  deck.addEventListener('durationchange', () => {
    if (deck === decks[active]) player.duration = Number.isFinite(deck.duration) ? deck.duration : 0
  })
  deck.addEventListener('loadedmetadata', () => {
    if (deck === decks[active] && startAt > 0) {
      deck.currentTime = startAt
      startAt = 0
    }
  })
  deck.addEventListener('play', () => {
    if (deck === decks[active]) player.playing = true
  })
  deck.addEventListener('pause', () => {
    if (deck !== decks[active]) return
    player.playing = false
    saveResume()
  })
  deck.addEventListener('ended', () => {
    if (deck === decks[active]) songEnded()
  })
  deck.addEventListener('error', () => {
    if (deck !== decks[active] || !deck.src) return
    const song = current()
    if (song) toast(t('gp2.cant_play', { title: song.title }), true)
    player.playing = false
  })
}

const canPlay = (mime: string) => decks[0].canPlayType(mime) !== ''

/** Records the song being left in your history. */
function report(playLess = false) {
  const song = current()
  if (song && heardMs > 0) api.goPlayed(song.id, heardMs, playLess).catch(() => {})
  heardMs = 0
}

/** Starts the song at `index`. Songs this device can't play are skipped. */
async function start(index: number, autoplay = true) {
  const song = player.queue[index]
  if (!song) return
  added.delete(song)
  addedToEnd.delete(song)
  const mine = ++generation
  player.loading = true
  try {
    let links: PlayLinks
    if (preloaded?.trackId === song.id) {
      links = preloaded.links
      // The other deck has it loaded already: switch to it.
      decks[active].pause()
      active = 1 - active
    } else {
      links = await linksFor(song.id)
      if (mine !== generation) return
      decks[active].pause()
      decks[active].src = links.url
    }
    preloaded = null
    if (!canPlay(links.mime)) {
      toast(t('gp2.skipped', { title: song.title, mime: links.mime }), true)
      player.index = index
      return skipAhead()
    }
    const deck = decks[active]
    deck.volume = Math.min(1, Math.max(0, links.gain))
    player.index = index
    player.position = 0
    player.duration = song.duration_ms ? song.duration_ms / 1000 : 0
    player.downloadUrl = links.download_url
    heardMs = 0
    setMediaSession(song)
    wakeEqualizer()
    if (autoplay) await deck.play().catch(() => (player.playing = false))
    saveResume()
    preloadNext()
    if (player.radio && player.queue.length - index < 5) extendRadio()
  } catch (e) {
    toast(e instanceof Error ? e.message : t('gp2.play_failed'), true)
  } finally {
    if (mine === generation) player.loading = false
  }
}

/** Where the queue goes after `index`, or -1. */
function after(index: number): number {
  if (player.repeat === 'one') return index
  if (index + 1 < player.queue.length) return index + 1
  return player.repeat === 'all' && player.queue.length ? 0 : -1
}

async function preloadNext() {
  const at = after(player.index)
  const song = player.queue[at]
  if (!song || at === player.index) return
  try {
    const links = await linksFor(song.id)
    if (player.queue[after(player.index)]?.id !== song.id || !canPlay(links.mime)) return
    const other = decks[1 - active]
    other.src = links.url
    other.load()
    preloaded = { trackId: song.id, links }
  } catch {
    preloaded = null
  }
}

function songEnded() {
  heardMs = Math.max(heardMs, player.duration * 1000)
  report()
  const at = after(player.index)
  if (at < 0) {
    player.playing = false
    saveResume()
    return
  }
  if (at === player.index) {
    decks[active].currentTime = 0
    decks[active].play().catch(() => {})
    return
  }
  start(at)
}

function skipAhead() {
  const at = after(player.index)
  if (at >= 0 && at !== player.index) start(at)
  else player.playing = false
}

/** Plays `tracks` from `from`, replacing the queue. */
export function playList(
  tracks: Track[],
  from = 0,
  options: { radio?: boolean; seed?: number; wild?: boolean } = {},
) {
  if (!tracks.length) return
  report()
  preloaded = null
  added.clear()
  player.wild = options.wild ?? false
  player.radio = (options.radio ?? false) || player.wild
  radioSeed = options.seed ?? null
  addedToEnd.clear()
  unshuffled = [...tracks]
  if (player.shuffle) {
    const first = tracks[from]
    const rest = shuffled(tracks.filter((_, i) => i !== from))
    player.queue = [first, ...rest]
    start(0)
  } else {
    player.queue = [...tracks]
    start(from)
  }
}

/** Nothing is loaded, or the queue played to its end. */
const idle = () => player.index < 0 || (!player.playing && decks[active].ended)

/** Puts copies of `tracks` in the queue at `at`, as songs you added. */
function insertAdded(tracks: Track[], at: number) {
  player.queue.splice(at, 0, ...tracks.map((t) => ({ ...t })))
  // The queue holds its own (reactive) copies: remember those.
  for (let i = at; i < at + tracks.length; i++) added.add(player.queue[i])
  preloaded = null
  preloadNext()
}

/** After the song playing and what you lined up before, ahead of the rest of
 * the album, playlist or radio, so several play in the order you chose them. */
export function playNext(tracks: Track[]) {
  if (idle()) return playList(tracks)
  const ahead = addSpot() - player.index - 1
  insertAdded(tracks, addSpot())
  const what = tracks.length === 1 ? t('gp2.song_q', { title: tracks[0].title }) : t('count.songs', { n: tracks.length })
  toast(ahead ? t('gp2.after', { what, n: ahead }) : t('gp2.next', { what }))
}

/** At the very end of the queue, after everything already there. */
export function addToEnd(tracks: Track[]) {
  if (idle()) return playList(tracks)
  const copies = tracks.map((t) => ({ ...t }))
  player.queue.push(...copies)
  // The queue's own (reactive) copies are what later code will see.
  const from = player.queue.length - copies.length
  for (let i = from; i < player.queue.length; i++) addedToEnd.add(player.queue[i])
  unshuffled.push(...player.queue.slice(from))
  preloaded = null
  preloadNext()
  toast(
    t('gp2.to_end', {
      what: tracks.length === 1 ? t('gp2.song_q', { title: tracks[0].title }) : t('count.songs', { n: tracks.length }),
    }),
  )
}

/** A tap on a song: plays it now, next, or at the end of the queue, as chosen
 * on your account page. With nothing playing, it plays. */
export function tapSong(track: Track, playNow: () => void) {
  if (idle() || prefs.tap === 'play') playNow()
  else if (prefs.tap === 'queue') playNext([track])
  else addToEnd([track])
}

/** Moves a song that's still to come to another place still to come. */
export function moveInQueue(from: number, to: number) {
  const last = player.queue.length - 1
  if (from <= player.index || from > last) return
  const target = Math.min(Math.max(to, player.index + 1), last)
  if (target === from) return
  const [song] = player.queue.splice(from, 1)
  player.queue.splice(target, 0, song)
  // Your order wins over the album's if shuffle is later turned off.
  if (!player.shuffle) unshuffled = player.queue.filter((t) => !added.has(t))
  preloaded = null
  preloadNext()
  saveResume()
}

/** Plays a song from Up next now. The songs that were ahead of it stay
 * coming up, after it; the one playing stays behind it for Previous. */
export function jumpTo(index: number) {
  report()
  const next = player.index + 1
  if (player.index >= 0 && index > next) {
    const [song] = player.queue.splice(index, 1)
    player.queue.splice(next, 0, song)
    index = next
    preloaded = null
  }
  start(index)
}

export function removeAt(index: number) {
  if (index === player.index) return
  const [gone] = player.queue.splice(index, 1)
  added.delete(gone)
  addedToEnd.delete(gone)
  if (index < player.index) player.index--
  const at = unshuffled.findIndex((t) => t.id === gone.id)
  if (at >= 0) unshuffled.splice(at, 1)
  preloaded = null
  preloadNext()
}

export function toggle() {
  const deck = decks[active]
  if (player.index < 0) return
  if (deck.paused) {
    wakeEqualizer()
    deck.play().catch(() => {})
  } else deck.pause()
}

export function next() {
  if (player.index < 0) return
  report()
  const at = player.index + 1 < player.queue.length ? player.index + 1 : player.repeat === 'all' ? 0 : -1
  if (at >= 0) start(at)
}

/** Skips and counts it against the song: radio plays it (and songs like it)
 * less. A plain skip doesn't, since it may only mean "the next one, now". */
export function nextPlayLess() {
  if (player.index < 0) return
  // Counts as heard for a moment at least, so the report isn't dropped.
  if (heardMs <= 0) heardMs = 1
  report(true)
  const at = player.index + 1 < player.queue.length ? player.index + 1 : player.repeat === 'all' ? 0 : -1
  if (at >= 0) start(at)
}

/** Back to the start of the song, or the one before when near the start. */
export function previous() {
  if (player.index < 0) return
  if (decks[active].currentTime > 3 || player.index === 0) {
    decks[active].currentTime = 0
    return
  }
  report()
  start(player.index - 1)
}

export function seek(seconds: number) {
  const deck = decks[active]
  if (Number.isFinite(seconds)) deck.currentTime = Math.max(0, seconds)
}

export function setShuffle(on: boolean) {
  player.shuffle = on
  const song = current()
  if (!song) return
  // Songs you added stay right after the song playing either way.
  const picks = player.queue.slice(player.index + 1).filter((t) => added.has(t))
  if (on) {
    const rest = shuffled(player.queue.filter((t, i) => i !== player.index && !added.has(t)))
    player.queue = [song, ...picks, ...rest]
    player.index = 0
  } else {
    let at = unshuffled.indexOf(song)
    if (at < 0) at = unshuffled.findIndex((t) => t.id === song.id)
    player.queue =
      at < 0 ? [song, ...picks, ...unshuffled] : [...unshuffled.slice(0, at + 1), ...picks, ...unshuffled.slice(at + 1)]
    player.index = Math.max(0, at)
  }
  preloaded = null
  preloadNext()
}

export function cycleRepeat() {
  player.repeat = player.repeat === 'off' ? 'all' : player.repeat === 'all' ? 'one' : 'off'
  preloaded = null
  preloadNext()
}

/** Radio from a song: it and songs like it. The song playing carries on,
 * and so do songs you added; the radio takes over after them. */
export async function startRadio(track: Track) {
  try {
    const songs = await api.goRadio(track.id)
    if (idle()) {
      // From the song that just ended: it doesn't start over.
      if (songs.length > 1 && songs[0]?.id === current()?.id) songs.shift()
      playList(songs, 0, { radio: true, seed: track.id })
      toast(t('gp2.radio', { title: track.title }))
      return
    }
    const keep = player.queue.slice(0, addSpot())
    // From the song playing: it isn't played twice.
    if (songs[0]?.id === current()?.id) songs.shift()
    player.queue = [...keep, ...songs]
    unshuffled = [...keep.filter((t) => !added.has(t)), ...songs]
    player.radio = true
    player.wild = false
    radioSeed = track.id
    preloaded = null
    preloadNext()
    toast(t('gp2.radio_after', { title: track.title }))
  } catch (e) {
    toast(e instanceof Error ? e.message : t('player.radio_failed'), true)
  }
}

/** Plays a song now, then songs like it. */
export async function playRadio(track: Track) {
  try {
    playList(await api.goRadio(track.id), 0, { radio: true, seed: track.id })
  } catch (e) {
    toast(e instanceof Error ? e.message : t('gp2.play_failed'), true)
  }
}

/** Wild play: songs at random from your whole library, more often ones you
 * like or play through, and more as it runs low. */
export async function playWild() {
  try {
    const songs = await api.goWild()
    if (!songs.length) return toast(t('gh.wild_failed'), true)
    playList(songs, 0, { wild: true })
    toast(t('pls.wild_started'))
  } catch (e) {
    toast(e instanceof Error ? e.message : t('gh.wild_failed'), true)
  }
}

let extending = false
/** How many songs already lined up a request for more radio can name. */
const RADIO_EXCLUDE = 400

/** The song a personal radio started from. */
let radioSeed: number | null = null

async function extendRadio() {
  const last = player.queue[player.queue.length - 1]
  if (!last || extending) return
  extending = true
  try {
    const known = new Set(player.queue.map((t) => t.id))
    // The newest are what matter if the queue has grown very long.
    const lined = [...known].slice(-RADIO_EXCLUDE)
    if (player.wild) {
      // The server leaves out what's lined up, and starts over in a small library.
      const more = await api.goWild(lined)
      player.queue.push(...more)
      unshuffled.push(...more)
      return
    }
    // From the song it started with, so it stays around that artist. Only when
    // that has nothing left does it wander on from the last song.
    let more = (await api.goRadio(radioSeed ?? last.id, lined)).filter((t) => !known.has(t.id))
    if (!more.length && radioSeed !== null) {
      more = (await api.goRadio(last.id, lined)).filter((t) => !known.has(t.id))
    }
    player.queue.push(...more)
    unshuffled.push(...more)
  } catch {
    // Radio just ends.
  } finally {
    extending = false
  }
}

/** Carries on where you left off, here or on another device. */
export function carryOn(songs: Track[], order: number[], position: number, positionMs: number) {
  const byId = new Map(songs.map((s) => [s.id, s]))
  const queue = order.map((id) => byId.get(id)).filter((t): t is Track => !!t)
  if (!queue.length) return
  report()
  preloaded = null
  added.clear()
  addedToEnd.clear()
  radioSeed = null
  player.radio = false
  player.wild = false
  player.shuffle = false
  unshuffled = [...queue]
  player.queue = queue
  startAt = positionMs / 1000
  start(Math.min(Math.max(0, position), queue.length - 1))
}

function saveResume() {
  if (player.index < 0) return
  lastSave = Date.now()
  api
    .goSaveResume(
      player.queue.map((t) => t.id),
      player.index,
      decks[active].currentTime * 1000,
    )
    .catch(() => {})
}

/** Stops everything, for signing out. */
export function stop() {
  report()
  for (const deck of decks) {
    deck.pause()
    deck.removeAttribute('src')
    deck.load()
  }
  preloaded = null
  player.queue = []
  player.index = -1
  player.playing = false
  if ('mediaSession' in navigator) {
    navigator.mediaSession.metadata = null
    navigator.mediaSession.playbackState = 'none'
  }
}

/** Takes everything after the song playing out of the queue. Gives back how to undo it. */
export function clearUpcoming(): () => void {
  const playing = current()
  const gone = player.queue.slice(player.index + 1)
  const before = [...unshuffled]
  const seed = radioSeed
  const radio = player.radio
  const wild = player.wild
  player.queue.splice(player.index + 1)
  if (playing) unshuffled = unshuffled.filter((t) => t.id === playing.id)
  else unshuffled = []
  for (const track of gone) {
    added.delete(track)
    addedToEnd.delete(track)
  }
  // Radio would only fill it up again.
  radioSeed = null
  player.radio = false
  player.wild = false
  preloaded = null
  return () => {
    if (player.index < 0) return
    player.queue.splice(player.index + 1, 0, ...gone)
    unshuffled = before
    radioSeed = seed
    player.radio = radio
    player.wild = wild
    preloadNext()
  }
}

/** Stops the song playing and empties the queue. Gives back how to undo it. */
export function clearAll(): () => void {
  const queue = [...player.queue]
  const index = player.index
  const at = decks[active].currentTime
  const before = [...unshuffled]
  const seed = radioSeed
  const radio = player.radio
  const wild = player.wild
  stop()
  radioSeed = null
  player.radio = false
  player.wild = false
  unshuffled = []
  return () => {
    if (player.index >= 0 || index < 0) return
    player.queue = queue
    unshuffled = before
    radioSeed = seed
    player.radio = radio
    player.wild = wild
    startAt = at
    start(index)
  }
}

function shuffled<T>(items: T[]): T[] {
  const out = [...items]
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1))
    ;[out[i], out[j]] = [out[j], out[i]]
  }
  return out
}

function setMediaSession(song: Track) {
  if (!('mediaSession' in navigator)) return
  navigator.mediaSession.metadata = new MediaMetadata({
    title: song.title,
    artist: song.artist ?? '',
    album: song.album ?? '',
    artwork: song.art_hash ? [{ src: `/api/art/${song.art_hash}?size=512`, sizes: '512x512' }] : [],
  })
}

function updatePositionState() {
  if (!('mediaSession' in navigator) || !player.duration) return
  try {
    navigator.mediaSession.setPositionState({
      duration: player.duration,
      position: Math.min(player.position, player.duration),
      playbackRate: 1,
    })
  } catch {
    // Some browsers reject a position past the end while loading.
  }
}

if ('mediaSession' in navigator) {
  const handlers: [MediaSessionAction, MediaSessionActionHandler][] = [
    ['play', () => toggle()],
    ['pause', () => toggle()],
    ['nexttrack', () => next()],
    ['previoustrack', () => previous()],
    ['seekto', (d) => d.seekTime !== undefined && seek(d.seekTime)],
  ]
  for (const [action, handler] of handlers) {
    try {
      navigator.mediaSession.setActionHandler(action, handler)
    } catch {
      // Not every browser knows every action.
    }
  }
}

// Leaving the page counts as where you got to.
window.addEventListener('pagehide', () => {
  report()
  saveResume()
})
