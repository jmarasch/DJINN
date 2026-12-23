// A node's screen tries pages in the order its settings give (`?order=`,
// from Main's Admin > Nodes): timed lyrics while the song has them, the
// visualizer while there's music (a song playing or paused, or songs lined
// up, even with the music stopped) and the node can draw it (or the
// visualizer with the song's timed lyrics in a box on the left), and the TV
// page. The
// node's own page holds this one in a frame and draws the visualizer under
// it, so this page tells it what it shows and hears whether there's sound.

export type ScreenPage = 'lyrics' | 'visual' | 'visual_lyrics' | 'tv'

const params = new URLSearchParams(location.search)
/** The pages to try, or empty when this isn't a node's screen with an order. */
export const order: ScreenPage[] = (params.get('order') ?? '')
  .split(',')
  .filter((p): p is ScreenPage => p === 'lyrics' || p === 'visual' || p === 'visual_lyrics' || p === 'tv')

const framed = window.parent !== window
/** Shown on a node's own screen, where there's nowhere else to go. */
export const onNodeScreen = params.has('screen_for')

/** Full screen for the whole page: the visualizer page around this one when
 * it's in that frame, otherwise this page. */
export function toggleFullscreen() {
  let doc = document
  try {
    if (framed && window.top) doc = window.top.document
  } catch {
    // A node's page (another address): only this frame can go full screen.
  }
  if (doc.fullscreenElement) void doc.exitFullscreen()
  else doc.documentElement.requestFullscreen?.().catch(() => {})
}
/** The visualizer gives up after this long without the node saying it can
 * draw, so the gap between songs or a moment's hiccup doesn't send the
 * screen away. */
const DIFFICULTY_MS = 10_000

/** When the node last said it can draw (its sound feed is answering). */
let readyAt = $state(0)
let now = $state(performance.now())

if (framed && order.length) {
  window.addEventListener('message', (e) => {
    if (e.source !== window.parent) return
    if (e.data?.djinn === 'visual-ready' && e.data.ready) readyAt = performance.now()
  })
  setInterval(() => (now = performance.now()), 1000)
}

/** The node's visualizer has had its sound feed lately. */
export function visualReady(): boolean {
  return readyAt > 0 && now - readyAt < DIFFICULTY_MS
}

/** What the screen knows of the music: a song playing or paused, whether it
 * has timed lyrics, and whether songs are lined up after it. */
export interface Music {
  playing: boolean
  timed: boolean
  lined: boolean
}

/** Songs lined up: the next one or the auto mix's plan. */
export const linedUp = (next: { up_next: unknown; later?: unknown[] }) => !!next.up_next || (next.later?.length ?? 0) > 0

/** Which page to show now: the first in the order that can, or the first if
 * none can. */
export function choose(song: Music): ScreenPage {
  for (const page of order) {
    if (page === 'tv') return page
    if (page === 'lyrics' && song.playing && song.timed) return page
    if ((page === 'visual' || page === 'visual_lyrics') && (song.playing || song.lined) && visualReady()) return page
  }
  return order[0] ?? 'tv'
}

/** The node page framing this one, when the browser says (Chromium does);
 * otherwise any, which the page's frame-ancestors rule already limits to
 * this computer and accepted nodes. */
function parentOrigin(): string {
  const ancestors = (location as Location & { ancestorOrigins?: DOMStringList }).ancestorOrigins
  return ancestors && ancestors.length > 0 ? ancestors[0] : '*'
}

/** Tells the node's page what this one shows, so it draws the visual only
 * when it's wanted, and the song playing, so its visualizers can take turns
 * with each song. */
export function announce(page: ScreenPage, song: number | null) {
  // The node draws the visual for both visualizer pages.
  const mode = page === 'visual_lyrics' ? 'visual' : page
  if (framed) window.parent.postMessage({ djinn: 'screen-mode', mode, song }, parentOrigin())
}

/** The same screen as another page (`/tv` or `/lyrics`), keeping its settings. */
export function pageUrl(page: 'tv' | 'lyrics'): string {
  return `/${page}${location.search}`
}
