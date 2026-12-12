// The MilkDrop frame: draws presets with Butterchurn from the sound the
// visualizer screen sends (see `protocol.ts`). DJINN's own presets are
// bundled here; added ones arrive as text and are converted on the spot.
import butterchurnModule from 'butterchurn'
import converterModule from 'milkdrop-preset-converter'
import type { FromMilk, Levels, Textures, ToMilk } from './protocol'
import { bracketPreset, fixConverted } from './bracket'
import { Smoother } from '../lib/nodeVisual'

// Both are older bundles whose exports may sit one level down.
const unwrap = <T>(module: T): T => ((module as { default?: T }).default ?? module) as T
const butterchurn = 'createVisualizer' in butterchurnModule ? butterchurnModule : unwrap(butterchurnModule)
const converter = 'convertPreset' in converterModule ? converterModule : unwrap(converterModule)

const OWN = import.meta.glob('./presets/*.milk', {
  eager: true,
  query: '?raw',
  import: 'default',
}) as Record<string, string>
const own = (id: string) => OWN[`./presets/${id}.milk`]

const SAMPLES = 1024
/** Opened only to make thumbnails: nothing drawn on its own. */
const THUMBS = new URLSearchParams(location.search).has('thumbs')
const canvas = document.getElementById('milk') as HTMLCanvasElement
const audio = new AudioContext()
const scale = Math.min(window.devicePixelRatio || 1, 2)
// Butterchurn draws at the canvas's own size, which the page sets. It is
// given the size in the screen's pixels: it draws its last step at the width
// and height it's given, without the pixel ratio, so on a phone (or a scaled
// screen) the picture would fill only a corner.
const sizeCanvas = () => {
  canvas.width = Math.max(1, Math.round(window.innerWidth * scale))
  canvas.height = Math.max(1, Math.round(window.innerHeight * scale))
}
sizeCanvas()
const visualizer = THUMBS
  ? null
  : butterchurn.createVisualizer(audio, canvas, {
      width: canvas.width,
      height: canvas.height,
      pixelRatio: 1,
      textureRatio: 1,
    })

/** DJINN's own levels as a texture presets can read (`sampler_djinn`), 128
 * across and 4 down, each level 0 to 255 in red: row 0 the 24 bands, row 1
 * the 96 finer rows, row 2 the wave (left in red, right in green, 128 points,
 * 128 is silence), row 3 the left and right needles, bass, mid, treble, the
 * beat, slow bass and mid, how far into the newest moment it is and that
 * moment's number (0 to 255, turning over), row 4 the bass (red) and whether a
 * beat came (green) in each of the last 128 moments, newest first. They move as DJINN's own styles see them (`Smoother`). */
interface Renderer {
  gl: WebGL2RenderingContext
  image: {
    samplers: Record<string, WebGLTexture | null>
    bindTexture(texture: WebGLTexture | null, data: TexImageSource, width: number, height: number): void
  }
}

const rendererOf = (drawer: unknown) => (drawer as { renderer: Renderer }).renderer

/** Each drawer's textures, by sampler name, kept and drawn over again. */
const madeTextures = new WeakMap<object, Map<string, WebGLTexture | null>>()

/** Hands a drawer the pictures a preset draws with: each sampler its shaders
 * read gets its texture (one with none keeps Butterchurn's clouds). */
async function useTextures(drawer: object, textures: Textures | undefined) {
  if (!textures) return
  const image = rendererOf(drawer).image
  let made = madeTextures.get(drawer)
  if (!made) {
    made = new Map()
    madeTextures.set(drawer, made)
  }
  for (const [sampler, file] of Object.entries(textures)) {
    try {
      const picture = await createImageBitmap(typeof file === 'string' ? new Blob([fromBase64(file)]) : file)
      let texture = made.get(sampler)
      if (!texture) {
        texture = image.samplers[sampler] ?? null
        // Never a built-in one.
        if (texture) continue
        texture = rendererOf(drawer).gl.createTexture()
        made.set(sampler, texture)
      }
      image.bindTexture(texture, picture, picture.width, picture.height)
      image.samplers[sampler] = texture
      picture.close()
    } catch (e) {
      console.warn(`The texture ${sampler} won't load:`, e)
    }
  }
}

const LEVELS_WIDE = 128
const LEVELS_ROWS = 5
/** Row 4's moments: a thirtieth of a second each, the newest first. */
const MOMENT_MS = 1000 / 30
/** Levels older than this count as silence. */
const LEVELS_STALE_MS = 1000

class DjinnLevels {
  private gl: WebGL2RenderingContext
  private texture: WebGLTexture | null
  private data = new Uint8Array(LEVELS_WIDE * LEVELS_ROWS * 4)
  readonly sound = new Smoother()
  private bassBefore: number[] = []
  private beatBefore: number[] = []
  private momentAt = 0
  private moment = 0
  /** A beat came during the moment under way. */
  private beatNow = 0

  constructor(drawer: unknown) {
    // Butterchurn's own drawer: its graphics context and the textures it
    // hands shaders by sampler name.
    const renderer = rendererOf(drawer)
    const gl = renderer.gl
    this.gl = gl
    this.texture = gl.createTexture()
    const was = gl.getParameter(gl.TEXTURE_BINDING_2D)
    gl.bindTexture(gl.TEXTURE_2D, this.texture)
    for (const [name, value] of [
      [gl.TEXTURE_MIN_FILTER, gl.NEAREST],
      [gl.TEXTURE_MAG_FILTER, gl.NEAREST],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ])
      gl.texParameteri(gl.TEXTURE_2D, name, value)
    this.upload()
    gl.bindTexture(gl.TEXTURE_2D, was)
    renderer.image.samplers.djinn = this.texture
  }

  private upload() {
    const gl = this.gl
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, LEVELS_WIDE, LEVELS_ROWS, 0, gl.RGBA, gl.UNSIGNED_BYTE, this.data)
  }

  /** Moves the levels on to `now` with `levels` (null for silence) and
   * hands them to the graphics chip. */
  step(levels: Levels | null, gain: number, now: number) {
    const s = this.sound
    s.gain = gain
    s.step(levels, now)
    this.beatNow = Math.max(this.beatNow, s.beat > 0.95 ? 1 : 0)
    if (!this.momentAt || now - this.momentAt > MOMENT_MS * LEVELS_WIDE) this.momentAt = now
    while (now - this.momentAt >= MOMENT_MS) {
      this.bassBefore.unshift(s.bass)
      this.beatBefore.unshift(this.beatNow)
      this.bassBefore.length = Math.min(this.bassBefore.length, LEVELS_WIDE)
      this.beatBefore.length = Math.min(this.beatBefore.length, LEVELS_WIDE)
      this.beatNow = 0
      this.moment = (this.moment + 1) % 256
      this.momentAt += MOMENT_MS
    }
    const d = this.data
    d.fill(0)
    const put = (row: number, i: number, value: number, channel = 0) => {
      if (i < LEVELS_WIDE) d[(row * LEVELS_WIDE + i) * 4 + channel] = Math.round(Math.max(0, Math.min(1, value)) * 255)
    }
    s.bands.forEach((v, i) => put(0, i, v))
    s.fine.forEach((v, i) => put(1, i, v))
    s.left.forEach((v, i) => put(2, i, v * 0.5 + 0.5, 0))
    s.right.forEach((v, i) => put(2, i, v * 0.5 + 0.5, 1))
    ;[s.needles[0], s.needles[1], s.bass, s.mid, s.treble, s.beat, s.slowBass, s.slowMid].forEach((v, i) => put(3, i, v))
    put(3, 8, (now - this.momentAt) / MOMENT_MS)
    put(3, 9, this.moment / 255)
    this.bassBefore.forEach((v, i) => put(4, i, v, 0))
    this.beatBefore.forEach((v, i) => put(4, i, v, 1))
    const gl = this.gl
    const was = gl.getParameter(gl.TEXTURE_BINDING_2D)
    gl.bindTexture(gl.TEXTURE_2D, this.texture)
    this.upload()
    gl.bindTexture(gl.TEXTURE_2D, was)
  }
}

const mono = new Uint8Array(SAMPLES)
const left = new Uint8Array(SAMPLES).fill(128)
const right = new Uint8Array(SAMPLES).fill(128)
/** DJINN's levels now, when they came and the look's intensity. */
let heard: Levels | null = null
let heardAt = 0
let heardGain = 1
const levels = visualizer ? new DjinnLevels(visualizer) : null

/** Bytes from base64 text. */
function fromBase64(text: string): Uint8Array<ArrayBuffer> {
  const raw = atob(text)
  const bytes = new Uint8Array(raw.length)
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i)
  return bytes
}

function hear(pcm: Uint8Array | null, gain: number) {
  for (let i = 0; i < SAMPLES; i++) {
    const l = pcm ? 128 + (pcm[i] - 128) * gain : 128
    const r = pcm ? 128 + (pcm[SAMPLES + i] - 128) * gain : 128
    left[i] = Math.max(0, Math.min(255, Math.round(l)))
    right[i] = Math.max(0, Math.min(255, Math.round(r)))
    mono[i] = (left[i] + right[i]) >> 1
  }
}

/** DJINN GO for Android, when the frame runs in its web view (`?app`):
 * what it's told comes through `window.milk`, and what it says goes back
 * through this. */
const app = (window as unknown as { djinnApp?: { say(json: string): void } }).djinnApp

const say = (message: FromMilk) => {
  if (app) app.say(JSON.stringify(message))
  else window.parent.postMessage(message, '*')
}

/** Converted presets, kept: converting takes a moment. */
const converted = new Map<string, object>()
let wanted = ''

async function convert(id: string, text: string | undefined): Promise<object> {
  let preset = converted.get(id)
  if (!preset) {
    const source = text ?? own(id)
    if (!source) throw new Error('no such preset')
    const made = (await converter.convertPreset(bracketPreset(source))) as { warp?: string; comp?: string }
    made.warp = fixConverted(made.warp ?? '', 'warp')
    made.comp = fixConverted(made.comp ?? '', 'comp')
    preset = made
    converted.set(id, preset)
  }
  return preset
}

const failed = (id: string, e: unknown) =>
  say({
    milk: 'failed',
    id,
    error: e instanceof Error ? e.message : String(e),
  })

async function show(id: string, text: string | undefined, blend: number, textures?: Textures) {
  if (!visualizer) return
  wanted = id
  try {
    const preset = await convert(id, text)
    if (wanted !== id) return
    await useTextures(visualizer, textures)
    if (wanted !== id) return
    visualizer.loadPreset(preset, blend)
    say({ milk: 'shown', id })
  } catch (e) {
    failed(id, e)
  }
}

/** A moment for the rest of the page (a message round trip, which hidden
 * frames don't slow down the way they do timers). */
function breather(): Promise<void> {
  return new Promise((resolve) => {
    const channel = new MessageChannel()
    channel.port1.onmessage = () => resolve()
    channel.port2.postMessage(null)
  })
}

/** Thumbnails, one at a time, each on a fresh drawer of its own size. */
let thumbs = Promise.resolve()
function thumb(m: Extract<ToMilk, { milk: 'thumb' }>) {
  thumbs = thumbs.then(async () => {
    try {
      const preset = await convert(m.id, m.text)
      const paper = document.createElement('canvas')
      paper.width = m.width
      paper.height = m.height
      const drawer = butterchurn.createVisualizer(audio, paper, {
        width: m.width,
        height: m.height,
        pixelRatio: 1,
        textureRatio: 1,
      })
      await useTextures(drawer, m.textures)
      drawer.loadPreset(preset, 0)
      const own = new DjinnLevels(drawer)
      for (const [i, moment] of m.frames.entries()) {
        // Lets the page breathe between frames: this frame may share its
        // thread, and a thumbnail is a few seconds of drawing.
        if (i % 4 === 3) await breather()
        hear(moment.pcm, 1)
        own.step(moment.levels, 1, (i * 1000) / 30)
        drawer.render({
          audioLevels: { timeByteArray: mono, timeByteArrayL: left, timeByteArrayR: right },
          elapsedTime: 1 / 30,
        })
      }
      // Read straight after drawing, before the picture is cleared.
      const url = paper.toDataURL('image/jpeg', 0.8)
      // Let go of the graphics chip's memory at once, not when collected.
      paper.getContext('webgl2')?.getExtension('WEBGL_lose_context')?.loseContext()
      say({ milk: 'thumb', id: m.id, url })
    } catch (e) {
      failed(m.id, e)
    }
  })
}

function told(m: ToMilk) {
  if (m?.milk === 'preset') void show(m.id, m.text, m.blend, m.textures)
  else if (m?.milk === 'sound') {
    hear(typeof m.pcm === 'string' ? fromBase64(m.pcm) : m.pcm, m.gain)
    heard = m.levels ?? null
    heardAt = performance.now()
    heardGain = m.gain
  }
  else if (m?.milk === 'thumb' && THUMBS) thumb(m)
}

if (app) {
  // Only the app's web view itself calls this; nothing else reaches it.
  ;(window as unknown as { milk: (m: ToMilk) => void }).milk = told
} else {
  window.addEventListener('message', (e: MessageEvent<ToMilk>) => {
    if (e.source === window.parent) told(e.data)
  })
}

if (visualizer) {
  const fit = () => {
    sizeCanvas()
    visualizer.setRendererSize(canvas.width, canvas.height)
  }
  window.addEventListener('resize', fit)
  const loop = () => {
    requestAnimationFrame(loop)
    const now = performance.now()
    levels?.step(now - heardAt < LEVELS_STALE_MS ? heard : null, heardGain, now)
    visualizer.render({
      audioLevels: {
        timeByteArray: mono,
        timeByteArrayL: left,
        timeByteArrayR: right,
      },
    })
  }
  requestAnimationFrame(loop)
}
say({ milk: 'ready' })
