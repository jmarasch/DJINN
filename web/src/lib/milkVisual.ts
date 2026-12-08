// The screen's side of the MilkDrop frame (`milkdrop.html`, which runs the
// presets sealed off from everything): tells it which preset to show and
// passes it the sound. See `src/milkdrop/protocol.ts`.

import type { FromMilk, Levels, Moment, ToMilk } from '../milkdrop/protocol'
import type { SoundFrame } from './nodeVisual'

/** DJINN's own presets, by name (the files are bundled in the frame). */
export const OWN_PRESETS: string[] = Object.keys(import.meta.glob('../milkdrop/presets/*.milk'))
  .map((path) => path.replace(/^.*\/(.+)\.milk$/, '$1'))
  .sort()

/** Seconds a preset fades into the next, unless the settings say. */
export const DEFAULT_BLEND = 2.5

/** A levels event without its samples, as the frame takes it. */
export const levelsOf = (frame: SoundFrame | null): Levels | null =>
  frame ? { b: frame.b, f: frame.f, l: frame.l, r: frame.r, v: frame.v } : null

/** Every sample from a levels event's `p`. */
export function decodePcm(p: string): Uint8Array {
  const raw = atob(p)
  const bytes = new Uint8Array(raw.length)
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i)
  return bytes
}

export class MilkVisual {
  private ready = false
  private wanted: { id: string; text?: string } | null = null
  /** Called when the frame can't show a preset. */
  onFailed: (id: string, error: string) => void = () => {}
  private listener = (e: MessageEvent<FromMilk>) => {
    if (e.source !== this.frame.contentWindow) return
    const m = e.data
    if (m?.milk === 'ready') {
      this.ready = true
      if (this.wanted) this.send({ milk: 'preset', ...this.wanted, blend: 0 })
    } else if (m?.milk === 'failed') {
      console.warn(`The MilkDrop preset ${m.id} won't run:`, m.error)
      this.onFailed(m.id, m.error)
    }
  }

  constructor(private frame: HTMLIFrameElement) {
    window.addEventListener('message', this.listener)
  }

  private send(message: ToMilk) {
    // The frame's origin is its own (sandboxed), so it can't be named here.
    this.frame.contentWindow?.postMessage(message, '*')
  }

  /** Shows a preset: DJINN's own by name, or an added one by its text,
   * fading from the last one over `blend` seconds. */
  show(id: string, text?: string, blend = DEFAULT_BLEND) {
    this.wanted = { id, text }
    if (this.ready) this.send({ milk: 'preset', id, text, blend })
  }

  /** What's heard now (null for silence), scaled by the look's intensity,
   * with DJINN's own measurement of it. */
  hear(pcm: Uint8Array | null, gain: number, levels: Levels | null = null) {
    if (this.ready) this.send({ milk: 'sound', pcm, gain, levels })
  }

  close() {
    window.removeEventListener('message', this.listener)
  }
}

/** Style prefix of a preset an admin added (`milkdrop.rs`). */
export const ADDED = 'milk:added:'

/** The id the frame knows a style by: `warp`, or `added:<name>`. */
export const milkId = (style: string) => style.slice('milk:'.length)

/** An added preset's name, or null for DJINN's own. */
export const addedName = (style: string) => (style.startsWith(ADDED) ? style.slice(ADDED.length) : null)

const texts = new Map<string, Promise<string>>()

/** An added preset's text from `base` (Main's Admin, the TV feed, or the
 * node's page), fetched once per page. */
export function presetText(base: string, name: string): Promise<string> {
  const key = `${base}/${name}`
  let text = texts.get(key)
  if (!text) {
    text = fetch(`${base}/${encodeURIComponent(name)}`).then((res) => {
      if (!res.ok) throw new Error(`the preset ${name} couldn't be fetched (${res.status})`)
      return res.text()
    })
    text.catch(() => texts.delete(key))
    texts.set(key, text)
  }
  return text
}

/** A thumbnail asked for: resolved with its picture, '' when the preset
 * won't draw, or null when it was called off. */
type Job = { id: string; text: string | undefined; frames: Moment[]; resolve: (url: string | null) => void }

/** How long one thumbnail may take before the next is started. */
const THUMB_TIMEOUT_MS = 20_000

/** Makes thumbnails of presets in a hidden frame of its own, one at a time,
 * the latest asked for first (what's on screen now), so a long list scrolled
 * past or a group left doesn't keep the new ones waiting. */
class MilkThumbs {
  private frame: HTMLIFrameElement | null = null
  private ready: Promise<void> | null = null
  private queue: Job[] = []
  private current: Job | null = null
  private timer = 0

  private open(): Promise<void> {
    if (this.ready) return this.ready
    const frame = document.createElement('iframe')
    frame.src = '/milkdrop.html?thumbs=1'
    frame.sandbox.add('allow-scripts')
    frame.setAttribute('aria-hidden', 'true')
    frame.tabIndex = -1
    frame.style.cssText = 'position:fixed;left:-10000px;top:0;width:320px;height:180px;border:0'
    this.frame = frame
    this.ready = new Promise((resolve) => {
      window.addEventListener('message', (e: MessageEvent<FromMilk>) => {
        if (e.source !== frame.contentWindow) return
        const m = e.data
        if (m?.milk === 'ready') resolve()
        else if (m?.milk === 'thumb') this.done(m.id, m.url)
        else if (m?.milk === 'failed') this.done(m.id, '')
      })
    })
    document.body.appendChild(frame)
    return this.ready
  }

  private done(id: string, url: string | null) {
    if (this.current?.id !== id) return
    clearTimeout(this.timer)
    this.current.resolve(url)
    this.current = null
    void this.next()
  }

  private async next() {
    if (this.current || !this.queue.length) return
    await this.open()
    if (this.current) return
    const job = this.queue.pop()
    if (!job) return
    this.current = job
    // A frame that never answers isn't taken for a preset that won't draw.
    this.timer = window.setTimeout(() => this.done(job.id, null), THUMB_TIMEOUT_MS)
    const message: ToMilk = { milk: 'thumb', id: job.id, text: job.text, frames: job.frames, width: 320, height: 180 }
    this.frame?.contentWindow?.postMessage(message, '*')
  }

  /** A picture of the preset after `frames` of sound: '' if it won't draw,
   * null if `cancel` called it off first. */
  make(id: string, text: string | undefined, frames: Moment[]): Promise<string | null> {
    this.cancel(id)
    return new Promise((resolve) => {
      this.queue.push({ id, text, frames, resolve })
      void this.next()
    })
  }

  /** Calls off a thumbnail not started yet. */
  cancel(id: string) {
    const at = this.queue.findIndex((job) => job.id === id)
    if (at >= 0) this.queue.splice(at, 1)[0].resolve(null)
  }
}

export const milkThumbs = new MilkThumbs()
