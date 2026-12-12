// What the visualizer screen and the MilkDrop frame (`milkdrop.html`) say to
// each other. The frame runs preset code, so it's sealed off (no sign-in, no
// network): everything it gets comes in these messages.

/** DJINN's own measurement of the same moment (`SoundFrame` without the
 * samples): what DJINN's own presets draw their bars and waves from. */
export interface Levels {
  b: number[]
  f: number[]
  l: number[]
  r: number[]
  v: number[]
}

/** One moment of sound for a thumbnail. */
export interface Moment {
  pcm: Uint8Array
  levels: Levels
}

/** A preset's textures (JPEG or PNG files), by sampler name: files, or
 * base64 text from DJINN GO for Android. */
export type Textures = Record<string, Blob | string>

/** Screen to frame. */
export type ToMilk =
  /** Show a preset: one of DJINN's own by `id`, or an added one's `text`
   * (a `.milk` file). `blend` is seconds of crossfade from the last one.
   * `textures` are the pictures it draws with, by the sampler name its
   * shaders use. */
  | { milk: 'preset'; id: string; text?: string; blend: number; textures?: Textures }
  /** What's heard now: 1024 samples left then 1024 right, 0 to 255 (128 is
   * silence), or null for silence, and DJINN's own `levels` of it. `gain`
   * scales it, for the look's intensity. */
  | { milk: 'sound'; pcm: Uint8Array | string | null; gain: number; levels?: Levels | null }
  /** A small picture of a preset (in a frame opened with `?thumbs`): drawn
   * frame by frame from `frames` (sound as above, a thirtieth of a second
   * each) and answered with `thumb`. */
  | {
      milk: 'thumb'
      id: string
      text?: string
      textures?: Textures
      frames: Moment[]
      width: number
      height: number
    }

/** Frame to screen. */
export type FromMilk =
  | { milk: 'ready' }
  | { milk: 'shown'; id: string }
  | { milk: 'failed'; id: string; error: string }
  | { milk: 'thumb'; id: string; url: string }
