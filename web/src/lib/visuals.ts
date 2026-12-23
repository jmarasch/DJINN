// Visualizers for node screens: every style, the settings Main keeps for
// them (`/api/visuals`, a node's own in its screen settings), a made-up song
// for previews, and thumbnails drawn from it.

import { GlVisual } from './nodeGlVisual'
import {
  isGlStyle,
  ShapeVisual,
  Smoother,
  type Lightning,
  type ShapeStyle,
  type SoundFrame,
  type VisualStyle,
} from './nodeVisual'
import { t } from './i18n.svelte'
import { ADDED, milkId, milkThumbs, OWN_PRESETS } from './milkVisual'
import type { Textures } from '../milkdrop/protocol'

export interface Look {
  /** How strongly it reacts, 0.25 to 3. */
  intensity: number
  colors: 'default' | 'rainbow'
  /** Rain's lightning; `hard` (the hardest beats) when not set. */
  lightning?: Lightning
  /** Rain's and Snow's gusts: bars between them, 0 for none; every bar
   * when not set. */
  gusts?: number
  /** How hard they blow, 0.25 to 3; 1 when not set. */
  gust_strength?: number
}

export interface Visuals {
  /** The styles in the rotation, in order. */
  styles: VisualStyle[]
  /** The next style with each song, every `every_secs`, or never. */
  change: 'song' | 'time' | 'never'
  every_secs: number
  /** Take turns in a random order instead of the list's. */
  shuffle?: boolean
  /** Seconds a MilkDrop preset fades into the next, 0 (a cut) to 10. */
  blend_secs?: number
  looks: Partial<Record<VisualStyle, Look>>
}

export const DEFAULT_LOOK: Look = { intensity: 1, colors: 'default' }

export const DEFAULT_VISUALS: Visuals = {
  styles: ['spectrogram', 'bars', 'wave', 'ring', 'plasma', 'tunnel'],
  change: 'song',
  every_secs: 60,
  blend_secs: 2.5,
  looks: {},
}

export interface StyleInfo {
  style: VisualStyle
  name: string
  about: string
  /** Drawn on the graphics chip: smooth on most boxes, too much for some. */
  chip: boolean
  /** A MilkDrop preset (DJINN's own here; added ones are listed apart). */
  milk?: boolean
}

/** A style's entry; its name (`visual.<style>`, shared with the Android app)
 * and description (`visual.about_<style>`) follow the chosen language. */
const info = (style: VisualStyle, chip: boolean): StyleInfo => ({
  style,
  chip,
  get name() {
    return t(`visual.${style}`)
  },
  get about() {
    return t(`visual.about_${style}`)
  },
})

export const STYLES: StyleInfo[] = [
  info('bars', false),
  info('ring', false),
  info('mirror', false),
  info('wave', false),
  info('spectrogram', false),
  info('scope', false),
  info('mountain', false),
  info('vu', false),
  info('circle', false),
  info('particles', false),
  info('terrain', false),
  info('flyover', false),
  info('rain', false),
  info('snow', false),
  info('warp', true),
  info('tunnel', true),
  info('plasma', true),
  info('kaleidoscope', true),
  info('nebula', true),
  info('stars', true),
]

/** DJINN's own MilkDrop presets, named like the styles they're made after. */
export const MILK_STYLES: StyleInfo[] = OWN_PRESETS.map((name) => ({
  style: `milk:${name}` as VisualStyle,
  chip: true,
  milk: true,
  get name() {
    return t(`visual.${name}`)
  },
  get about() {
    return t('ve.milk_own_about')
  },
}))

export const styleInfo = (style: string) => [...STYLES, ...MILK_STYLES].find((s) => s.style === style)

export const lookOf = (visuals: Visuals, style: VisualStyle): Look => visuals.looks[style] ?? DEFAULT_LOOK

/** A made-up song for previews: a kick twice a second, a bass line, a
 * melody wandering about and some hiss, as the node would measure it. */
export function fakeSound(seconds: number): SoundFrame {
  const beat = seconds % 0.5
  const kick = Math.exp(-beat * 14)
  const notes = [220, 262, 330, 392, 349, 294]
  const melody = notes[Math.floor(seconds * 2) % notes.length]
  const bassNote = [55, 55, 73, 65][Math.floor(seconds / 2) % 4]
  // Loudness in dB-ish terms (0 to 1) at a frequency.
  const at = (hz: number) => {
    const near = (center: number, width: number) => Math.exp(-(Math.log2(hz / center) ** 2) / width)
    const level =
      0.85 * kick * near(60, 0.4) +
      0.6 * near(bassNote, 0.05) +
      0.7 * near(melody, 0.01) +
      0.45 * near(melody * 2, 0.01) +
      0.3 * near(melody * 3, 0.01) +
      0.25 * near(6000, 3) * (0.6 + 0.4 * Math.sin(seconds * 31)) +
      0.12 * Math.random()
    return Math.min(255, Math.round(Math.min(1, level) * 255))
  }
  const rows = (count: number, low: number) =>
    Array.from({ length: count }, (_, i) => at(low * (16000 / low) ** ((i + 0.5) / count)))
  const wave = (side: number) =>
    Array.from({ length: 128 }, (_, i) => {
      const t = seconds + (i / 128) * 0.021
      const s =
        0.45 * kick * Math.sin(2 * Math.PI * 60 * t) +
        0.25 * Math.sin(2 * Math.PI * melody * t + side) +
        0.15 * Math.sin(2 * Math.PI * bassNote * t)
      return Math.round((Math.max(-1, Math.min(1, s)) * 0.5 + 0.5) * 255)
    })
  const loud = Math.round((0.55 + 0.35 * kick) * 255)
  return { b: rows(24, 40), f: rows(96, 30), l: wave(0), r: wave(0.6), v: [loud, Math.round(loud * 0.92)] }
}

/** The made-up song's samples at `seconds`, as the MilkDrop frame takes
 * them: 1024 left then 1024 right, 0 to 255. */
export function fakePcm(seconds: number): Uint8Array {
  const kick = Math.exp(-(seconds % 0.5) * 14)
  const notes = [220, 262, 330, 392, 349, 294]
  const melody = notes[Math.floor(seconds * 2) % notes.length]
  const bassNote = [55, 55, 73, 65][Math.floor(seconds / 2) % 4]
  const pcm = new Uint8Array(2048)
  for (let side = 0; side < 2; side++) {
    for (let i = 0; i < 1024; i++) {
      const at = seconds + i / 44100
      const s =
        0.5 * kick * Math.sin(2 * Math.PI * 60 * at) +
        0.25 * Math.sin(2 * Math.PI * melody * at + side * 0.6) +
        0.2 * Math.sin(2 * Math.PI * bassNote * at) +
        0.06 * (Math.random() * 2 - 1)
      pcm[side * 1024 + i] = Math.round((Math.max(-1, Math.min(1, s)) * 0.5 + 0.5) * 255)
    }
  }
  return pcm
}

/** Draws a style from the made-up song, frame by frame. */
export class Preview {
  private sound = new Smoother()
  private shape: ShapeVisual | null = null
  private chip: GlVisual | null = null

  constructor(
    private canvas: HTMLCanvasElement,
    style: VisualStyle,
    look: Look,
  ) {
    this.sound.gain = look.intensity
    if (isGlStyle(style)) {
      this.chip = new GlVisual(canvas, style)
      this.chip.rainbow = look.colors === 'rainbow'
    } else {
      const ctx = canvas.getContext('2d')
      if (!ctx) throw new Error('no 2D canvas')
      this.shape = new ShapeVisual(ctx, style as ShapeStyle)
      this.shape.rainbow = look.colors === 'rainbow'
      this.shape.lightning = look.lightning ?? 'hard'
      this.shape.gustEvery = look.gusts ?? 1
      this.shape.gustStrength = look.gust_strength ?? 1
    }
  }

  /** Moves on to `ms` (in the made-up song and on screen). */
  draw(ms: number) {
    this.sound.step(fakeSound(ms / 1000), ms)
    if (this.chip) this.chip.draw(this.sound, ms)
    else this.shape?.draw(this.sound, ms)
  }

  /** Lets go of the graphics chip. */
  close() {
    this.chip?.close()
  }
}

const thumbs = new Map<string, Promise<string | null>>()

/** Forgets the added presets' thumbnails drawn on this page (after their
 * textures changed). */
export function forgetAddedThumbnails() {
  for (const key of [...thumbs.keys()]) if (key.startsWith(ADDED)) thumbs.delete(key)
}

/** Calls off an added preset's thumbnail that hasn't started drawing. */
export function cancelThumbnail(style: VisualStyle) {
  milkThumbs.cancel(milkId(style))
}

/** A short fingerprint of a preset's text (FNV-1a), to tell versions apart. */
function textKey(text: string): string {
  let hash = 0x811c9dc5
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i)
    hash = Math.imul(hash, 0x01000193)
  }
  return `${text.length}:${(hash >>> 0).toString(36)}`
}

/** A small picture of a style, a few seconds into the made-up song. A
 * MilkDrop preset is drawn in its sealed frame (`text` for an added one):
 * '' if it won't draw, null if `cancelThumbnail` called it off. */
export function thumbnail(style: VisualStyle, text?: string, textures?: Textures): Promise<string | null> {
  // An added preset replaced by another of its name draws anew.
  const key = text === undefined ? style : `${style}\n${textKey(text)}`
  let made: Promise<string | null> | undefined = thumbs.get(key)
  if (!made && style.startsWith('milk:')) {
    const frames = Array.from({ length: 120 }, (_, i) => ({ pcm: fakePcm(i / 30), levels: fakeSound(i / 30) }))
    const asked = milkThumbs.make(milkId(style), text, frames, textures)
    made = asked
    thumbs.set(key, asked)
    // One called off is asked for again next time.
    void asked.then((url) => {
      if (url === null && thumbs.get(key) === asked) thumbs.delete(key)
    })
  }
  if (!made) {
    made = new Promise<string>((resolve) => {
      // One at a time, between frames, so the page stays responsive.
      setTimeout(() => {
        try {
          const canvas = document.createElement('canvas')
          canvas.width = 320
          canvas.height = 180
          const preview = new Preview(canvas, style, DEFAULT_LOOK)
          // Ten seconds, so the spectrogram fills across.
          for (let ms = 0; ms <= 10_000; ms += 33) preview.draw(ms)
          const url = canvas.toDataURL('image/jpeg', 0.8)
          preview.close()
          resolve(url)
        } catch {
          resolve('')
        }
      }, thumbs.size * 30)
    })
    thumbs.set(style, made)
  }
  return made
}
