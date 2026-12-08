// The screen's side of the MilkDrop frame (`milkdrop.html`, which runs the
// presets sealed off from everything): tells it which preset to show and
// passes it the sound. See `src/milkdrop/protocol.ts`.

import type { FromMilk, Levels, Moment, Textures, ToMilk } from '../milkdrop/protocol'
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
  private wanted: { id: string; text?: string; textures?: Textures } | null = null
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

  /** Shows a preset: DJINN's own by name, or an added one by its text
   * (with the textures it draws with), fading from the last one over
   * `blend` seconds. */
  show(id: string, text?: string, blend = DEFAULT_BLEND, textures?: Textures) {
    this.wanted = { id, text, textures }
    if (this.ready) this.send({ milk: 'preset', id, text, blend, textures })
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

/** Samplers every preset has (`milkdrop.rs` `BUILT_IN_SAMPLERS`); any
 * other a preset's shaders read is a texture. */
const BUILT_IN_SAMPLERS = new Set([
  'main',
  'fw_main',
  'fc_main',
  'pw_main',
  'pc_main',
  'blur1',
  'blur2',
  'blur3',
  'noise_lq',
  'noise_lq_lite',
  'noise_mq',
  'noise_hq',
  'pw_noise_lq',
  'noisevol_lq',
  'noisevol_hq',
  'djinn',
])

/** The textures a preset's shaders read, by sampler name. */
export function texturesUsed(text: string): string[] {
  const found = new Set<string>()
  for (const [, name] of text.matchAll(/sampler_([A-Za-z0-9_]+)/g)) {
    if (!BUILT_IN_SAMPLERS.has(name.toLowerCase())) found.add(name)
  }
  return [...found]
}

/** Which texture a sampler asks for (`milkdrop.rs` `wants`): one by name,
 * or any (`rand00`), or any whose name starts so (`rand02_smalltiled`). A
 * `fw_` or similar in front only says how it's filtered. */
export function textureWanted(sampler: string): { name: string } | { startsWith: string } {
  const plain = sampler.toLowerCase().replace(/^(fw|fc|pw|pc)_/, '')
  const random = /^rand\d\d(?:_(.+))?$/.exec(plain)
  return random ? { startsWith: random[1] ?? '' } : { name: plain }
}

const textureLists = new Map<string, Promise<string[]>>()
const textureFiles = new Map<string, Promise<Blob | null>>()

/** Forgets the textures fetched, after textures are added or removed. */
export function forgetTextures() {
  textureLists.clear()
  textureFiles.clear()
}

/** The textures there are at `base` (`<preset base>-textures`). */
function textureNames(base: string): Promise<string[]> {
  let list = textureLists.get(base)
  if (!list) {
    list = fetch(base)
      .then((res) => (res.ok ? res.json() : []))
      .then((found: { name: string }[]) => found.map((t) => t.name))
      .catch(() => [])
    textureLists.set(base, list)
  }
  return list
}

function textureFile(base: string, name: string): Promise<Blob | null> {
  const key = `${base}/${name}`
  let file = textureFiles.get(key)
  if (!file) {
    file = fetch(`${base}/${encodeURIComponent(name)}`)
      .then((res) => (res.ok ? res.blob() : null))
      .catch(() => null)
    textureFiles.set(key, file)
  }
  return file
}

/** The textures a preset draws with, from the textures at `presetBase` plus
 * `-textures`, by sampler name; ones there are none of are left out (the
 * frame draws clouds instead, as Butterchurn does). Random ones are picked
 * afresh each time. */
export async function texturesFor(presetBase: string, text: string): Promise<Textures> {
  const samplers = texturesUsed(text)
  if (!samplers.length) return {}
  const base = `${presetBase}-textures`
  const names = await textureNames(base)
  const out: Textures = {}
  await Promise.all(
    samplers.map(async (sampler) => {
      const wanted = textureWanted(sampler)
      let name: string | undefined
      if ('name' in wanted) name = names.find((n) => n.toLowerCase() === wanted.name)
      else {
        const some = names.filter((n) => n.toLowerCase().startsWith(wanted.startsWith))
        name = some[Math.floor(Math.random() * some.length)]
      }
      if (name === undefined) return
      const file = await textureFile(base, name)
      if (file) out[sampler] = file
    }),
  )
  return out
}

/** The textures a preset uses that there are none of. */
export async function texturesMissing(presetBase: string, text: string): Promise<string[]> {
  const names = (await textureNames(`${presetBase}-textures`)).map((n) => n.toLowerCase())
  return texturesUsed(text).filter((sampler) => {
    const wanted = textureWanted(sampler)
    return 'name' in wanted ? !names.includes(wanted.name) : !names.some((n) => n.startsWith(wanted.startsWith))
  })
}

/** A thumbnail asked for: resolved with its picture, '' when the preset
 * won't draw, or null when it was called off. */
type Job = {
  id: string
  text: string | undefined
  textures: Textures | undefined
  frames: Moment[]
  resolve: (url: string | null) => void
}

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
    const message: ToMilk = {
      milk: 'thumb',
      id: job.id,
      text: job.text,
      textures: job.textures,
      frames: job.frames,
      width: 320,
      height: 180,
    }
    this.frame?.contentWindow?.postMessage(message, '*')
  }

  /** A picture of the preset after `frames` of sound: '' if it won't draw,
   * null if `cancel` called it off first. */
  make(id: string, text: string | undefined, frames: Moment[], textures?: Textures): Promise<string | null> {
    this.cancel(id)
    return new Promise((resolve) => {
      this.queue.push({ id, text, textures, frames, resolve })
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
