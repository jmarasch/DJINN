// What the visualizer screen and the MilkDrop frame (`milkdrop.html`) say to
// each other. The frame runs preset code, so it's sealed off (no sign-in, no
// network): everything it gets comes in these messages.

/** Screen to frame. */
export type ToMilk =
  /** Show a preset: one of DJINN's own by `id`, or an added one's `text`
   * (a `.milk` file). `blend` is seconds of crossfade from the last one. */
  | { milk: 'preset'; id: string; text?: string; blend: number }
  /** What's heard now: 1024 samples left then 1024 right, 0 to 255 (128 is
   * silence), or null for silence. `gain` scales it, for the look's intensity. */
  | { milk: 'sound'; pcm: Uint8Array | null; gain: number }
  /** A small picture of a preset (in a frame opened with `?thumbs`): drawn
   * frame by frame from `frames` (sound as above, a thirtieth of a second
   * each) and answered with `thumb`. */
  | { milk: 'thumb'; id: string; text?: string; frames: Uint8Array[]; width: number; height: number }

/** Frame to screen. */
export type FromMilk =
  | { milk: 'ready' }
  | { milk: 'shown'; id: string }
  | { milk: 'failed'; id: string; error: string }
  | { milk: 'thumb'; id: string; url: string }
