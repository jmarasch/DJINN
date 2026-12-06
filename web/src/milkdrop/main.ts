// The MilkDrop frame: draws presets with Butterchurn from the sound the
// visualizer screen sends (see `protocol.ts`). DJINN's own presets are
// bundled here; added ones arrive as text and are converted on the spot.
import butterchurnModule from 'butterchurn'
import converterModule from 'milkdrop-preset-converter'
import type { FromMilk, ToMilk } from './protocol'
import { bracketPreset, fixConverted } from './bracket'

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
// Butterchurn draws at the canvas's own size, which the page sets.
const sizeCanvas = () => {
  canvas.width = Math.max(1, Math.round(window.innerWidth * scale))
  canvas.height = Math.max(1, Math.round(window.innerHeight * scale))
}
sizeCanvas()
const visualizer = THUMBS
  ? null
  : butterchurn.createVisualizer(audio, canvas, {
      width: window.innerWidth,
      height: window.innerHeight,
      pixelRatio: scale,
      textureRatio: 1,
    })

const mono = new Uint8Array(SAMPLES)
const left = new Uint8Array(SAMPLES).fill(128)
const right = new Uint8Array(SAMPLES).fill(128)

function hear(pcm: Uint8Array | null, gain: number) {
  for (let i = 0; i < SAMPLES; i++) {
    const l = pcm ? 128 + (pcm[i] - 128) * gain : 128
    const r = pcm ? 128 + (pcm[SAMPLES + i] - 128) * gain : 128
    left[i] = Math.max(0, Math.min(255, Math.round(l)))
    right[i] = Math.max(0, Math.min(255, Math.round(r)))
    mono[i] = (left[i] + right[i]) >> 1
  }
}

const say = (message: FromMilk) => window.parent.postMessage(message, '*')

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

async function show(id: string, text: string | undefined, blend: number) {
  if (!visualizer) return
  wanted = id
  try {
    const preset = await convert(id, text)
    if (wanted !== id) return
    visualizer.loadPreset(preset, blend)
    say({ milk: 'shown', id })
  } catch (e) {
    failed(id, e)
  }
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
      drawer.loadPreset(preset, 0)
      for (const pcm of m.frames) {
        hear(pcm, 1)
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

window.addEventListener('message', (e: MessageEvent<ToMilk>) => {
  if (e.source !== window.parent) return
  const m = e.data
  if (m?.milk === 'preset') void show(m.id, m.text, m.blend)
  else if (m?.milk === 'sound') hear(m.pcm, m.gain)
  else if (m?.milk === 'thumb' && THUMBS) thumb(m)
})

if (visualizer) {
  const fit = () => {
    sizeCanvas()
    visualizer.setRendererSize(window.innerWidth, window.innerHeight)
  }
  window.addEventListener('resize', fit)
  const loop = () => {
    requestAnimationFrame(loop)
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
