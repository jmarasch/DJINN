// The visualizer a node draws on its own screen, from what its speaker plays
// (`/api/node/levels`). Bars, Ring, Mirror and Wave follow DJINN GO for
// Android's shapes; Spectrogram, Scope, Mountain, VU, Circle, Particles,
// Terrain, Flyover, Rain and Snow are the node's own (DJINN GO for Android draws
// them too, in `MoreVisuals.kt`: change both). The shader styles are in `nodeGlVisual.ts`.

export type ShapeStyle =
  | 'bars'
  | 'ring'
  | 'mirror'
  | 'wave'
  | 'spectrogram'
  | 'scope'
  | 'mountain'
  | 'vu'
  | 'circle'
  | 'particles'
  | 'terrain'
  | 'flyover'
  | 'rain'
  | 'snow'
export type GlStyle = 'warp' | 'tunnel' | 'plasma' | 'kaleidoscope' | 'nebula' | 'stars'
/** A MilkDrop preset (`milk:<name>`), drawn in the MilkDrop frame. */
export type MilkStyle = `milk:${string}`
export type VisualStyle = ShapeStyle | GlStyle | MilkStyle

export const GL_STYLES: GlStyle[] = ['warp', 'tunnel', 'plasma', 'kaleidoscope', 'nebula', 'stars']
export const isGlStyle = (style: string): style is GlStyle => (GL_STYLES as string[]).includes(style)
export const isMilkStyle = (style: string): style is MilkStyle => style.startsWith('milk:')

/** One measurement from the node, every number 0 to 255: `b` 24 bands, `f`
 * 96 finer rows, `l` and `r` the wave (128 is silence), `v` each side's
 * loudness. */
export interface SoundFrame {
  b: number[]
  f: number[]
  l: number[]
  r: number[]
  v: number[]
  /** Every sample (1024 left then 1024 right, base64), when asked for with
   * `full=true`: what MilkDrop presets read. */
  p?: string
}

/** Bands below this are bass, below `MID_TOP` mid, the rest treble (24
 * bands from 40 Hz to 16 kHz). */
const BASS_TOP = 8
const MID_TOP = 16
/** A beat is bass this far over what it has been lately. */
const BEAT_RISE = 0.08
const BEAT_FLOOR = 0.35
const BEAT_GAP_MS = 180
const BASS_FOLLOW = 0.08
const BEAT_FALL_PER_SECOND = 4
/** How slowly the slow parts follow, and the most one step moves them. */
const SLOW_SECONDS = 0.25
const MAX_STEP_SECONDS = 0.1
/** How fast a band falls back, in full heights a second. */
const FALL_PER_SECOND = 1.6
/** How much of the way to each new wave point it moves a frame. */
const WAVE_FOLLOW = 0.6
/** How long a VU needle takes to swing (seconds), as real ones do. */
const NEEDLE_SECONDS = 0.3
const LOW = [180, 140, 255]
const HIGH = [255, 255, 255]
const GAP = 0.2

const average = (list: number[]) => (list.length ? list.reduce((a, b) => a + b, 0) / list.length : 0)

/** Follows the sound smoothly (up at once, down gently), with bass, mid,
 * treble, beats and the slow motion the shader styles move by, as DJINN GO
 * for Android's `SoundReader` and `VisualMotion` do. */
export class Smoother {
  /** How strongly it reacts (a look's intensity). */
  gain = 1
  bands: number[] = []
  fine: number[] = []
  left: number[] = []
  right: number[] = []
  /** Each side's VU needle, 0 to 1. */
  needles = [0, 0]
  bass = 0
  mid = 0
  treble = 0
  /** 1 on a beat, falling away to 0. */
  beat = 0
  slowBass = 0
  slowMid = 0
  slowTreble = 0
  tunnel = 0
  stars = 0
  private last = 0
  private lastFrame: SoundFrame | null = null
  private bassAverage = 0
  private lastBeat = 0

  step(frame: SoundFrame | null, now: number) {
    const elapsed = this.last ? Math.min(0.2, (now - this.last) / 1000) : 0
    this.last = now
    const fall = FALL_PER_SECOND * elapsed
    const follow = (was: number, level: number) => (level > was ? level : Math.max(level, was - fall))
    const gained = (value: number) => Math.min(1, value * this.gain)
    const levels = (list: number[] | undefined, into: number[]) => {
      const length = list?.length ?? into.length
      for (let i = 0; i < length; i++) into[i] = follow(into[i] ?? 0, gained((list?.[i] ?? 0) / 255))
    }
    levels(frame?.b, this.bands)
    levels(frame?.f, this.fine)
    const wave = (list: number[] | undefined, into: number[]) => {
      const length = list?.length ?? into.length
      for (let i = 0; i < length; i++) {
        const point = list ? Math.max(-1, Math.min(1, (list[i] / 127.5 - 1) * this.gain)) : 0
        into[i] = (into[i] ?? 0) + (point - (into[i] ?? 0)) * WAVE_FOLLOW
      }
    }
    wave(frame?.l, this.left)
    wave(frame?.r, this.right)
    const swing = 1 - Math.exp(-elapsed / NEEDLE_SECONDS)
    this.needles = this.needles.map((was, i) => was + (gained((frame?.v[i] ?? 0) / 255) - was) * swing)

    const raw = (frame?.b ?? []).map((l) => gained(l / 255))
    this.bass = follow(this.bass, average(raw.slice(0, BASS_TOP)))
    this.mid = follow(this.mid, average(raw.slice(BASS_TOP, MID_TOP)))
    this.treble = follow(this.treble, average(raw.slice(MID_TOP)))
    // Beats, from each new measurement.
    this.beat = Math.max(0, this.beat - BEAT_FALL_PER_SECOND * elapsed)
    if (frame && frame !== this.lastFrame) {
      this.lastFrame = frame
      const bass = average(raw.slice(0, BASS_TOP))
      if (bass > this.bassAverage + BEAT_RISE && bass > BEAT_FLOOR && now - this.lastBeat > BEAT_GAP_MS) {
        this.beat = 1
        this.lastBeat = now
      }
      this.bassAverage += (bass - this.bassAverage) * BASS_FOLLOW
    }
    const by = Math.min(elapsed, MAX_STEP_SECONDS)
    const slow = 1 - Math.exp(-by / SLOW_SECONDS)
    this.slowBass += (this.bass - this.slowBass) * slow
    this.slowMid += (this.mid - this.slowMid) * slow
    this.slowTreble += (this.treble - this.slowTreble) * slow
    this.tunnel = (this.tunnel + by * (0.35 + 0.5 * this.slowBass)) % 3600
    // Only its fraction is used, so it can wrap without a jump.
    this.stars = (this.stars + by * (0.05 + 0.03 * this.slowBass)) % 1
  }
}

function mix(a: number[], b: number[], t: number): number[] {
  return a.map((v, i) => Math.round(v + (b[i] - v) * t))
}

function paint(level: number, hueAt: number | null = null): string {
  const t = Math.min(1, Math.max(0, level * level))
  // Rainbow: the color turns slowly across the picture, whiter when loud.
  const low = hueAt === null ? LOW : hslToRgb(hueAt)
  const [r, g, b] = mix(low, HIGH, hueAt === null ? t : t * 0.6)
  return `rgb(${r} ${g} ${b})`
}

function hslToRgb(turn: number): number[] {
  const h = (((turn % 1) + 1) % 1) * 6
  const x = 1 - Math.abs((h % 2) - 1)
  const [r, g, b] = h < 1 ? [1, x, 0] : h < 2 ? [x, 1, 0] : h < 3 ? [0, 1, x] : h < 4 ? [0, x, 1] : h < 5 ? [x, 0, 1] : [1, 0, x]
  return [r, g, b].map((v) => Math.round(70 + v * 185))
}

/** Terrain: pillars across and rows deep, seconds between rows, and the
 * tallest a pillar grows (in pillar widths). */
const TERRAIN_COLS = 37
/** Pillars across the front row that fit the screen; the rest show further back. */
const TERRAIN_SEEN = 21
const TERRAIN_ROWS = 18
const TERRAIN_ROW_SECS = 0.09
const TERRAIN_HEIGHT = 4.5

/** Flyover: pillars along each side of the board, the tallest a pillar
 * grows (in pillar widths), and how long the camera takes to circle it. */
const FLYOVER_SIZE = 22
const FLYOVER_HEIGHT = 4
const FLYOVER_TURN_SECS = 90

/** Rain and Snow: the most drops and flakes at once, how long a splash
 * lasts, and how long lightning lights the sky. */
const RAIN_MOST = 1200
const SNOW_MOST = 900
const SPLASH_SECS = 0.45
const FLASH_SECS = 0.55
/** How often Rain's lightning may strike (a look's setting). */
export type Lightning = 'off' | 'rare' | 'hard' | 'often'
export const LIGHTNINGS: Lightning[] = ['off', 'rare', 'hard', 'often']
/** Rain's and Snow's gusts (a look's setting): bars between them, 0 for
 * none, and how hard they blow, 0.25 to 3. */
export const GUST_EVERY = [0, 1, 2, 4, 8]
export const GUST_STRENGTH_LEAST = 0.25
export const GUST_STRENGTH_MOST = 3
/** For each, the least time (ms) between strikes on the hardest beats, and
 * after a strike before a clearly harder beat's. */
const STRIKE_GAPS: Record<Exclude<Lightning, 'off'>, [number, number]> = {
  rare: [20_000, 6_000],
  hard: [8_000, 2_000],
  often: [3_000, 1_000],
}
/** Lightning strikes on the hardest beats: one within `STRIKE_NEAR` of the
 * hardest lately, or one `STRIKE_RISE` harder (a drop after a build), which
 * waits less. That memory fades by `STRIKE_FADE` a second, so after a loud
 * stretch the quieter part's own big beats strike too. */
const STRIKE_NEAR = 0.01
const STRIKE_RISE = 0.05
const STRIKE_FADE = 0.01
/** Beats to a bar. Beats further apart or closer than these aren't taken
 * as the tempo. */
const BAR_BEATS = 4
const TEMPO_SLOWEST_MS = 1500
const TEMPO_FASTEST_MS = 250
/** Rain always leans `RAIN_LEAN` across for each step down. On the first
 * beat of each bar a gust changes the direction of the fall for a moment:
 * from a random side (against the lean more often than not), up to
 * `RAIN_GUST` across, rising and easing back over `GUST_BEATS` beats. */
const RAIN_LEAN = 0.12
const RAIN_GUST = 0.4
const GUST_BEATS = 2
/** Snow always drifts `SNOW_LEAN` of the height a second one way. Each
 * bar's gust blows from a random side, up to `SNOW_GUST` of the height a
 * second by the bass, and eases away. */
const SNOW_LEAN = 0.05
const SNOW_GUST = 0.3
/** How often a gust blows against the lean rather than with it. */
const GUST_AGAINST = 0.65

/** A gust's push: a random side (against the lean `GUST_AGAINST` of the
 * time) and strength, from -1 to 1 with the lean positive. */
function gustPush(): number {
  return (Math.random() < GUST_AGAINST ? -1 : 1) * (0.35 + Math.random() * 0.65)
}
/** Snow's drift along the bottom: columns across, its tallest (a share of
 * the height), and how fast it melts (shares a second, more when quiet). */
const DRIFT_COLS = 96
const DRIFT_MOST = 0.1
const MELT = 0.001
const MELT_QUIET = 0.006

/** How long rainbow colors take to go all the way around. */
const RAINBOW_MS = 30_000

/** Dark purple through red and orange to pale yellow, as spectrograms are
 * often drawn. */
const HEAT = [
  [0, 0, 4],
  [40, 11, 84],
  [101, 21, 110],
  [159, 42, 99],
  [212, 72, 66],
  [245, 125, 21],
  [250, 193, 39],
  [252, 255, 164],
]

function heat(level: number): number[] {
  const at = Math.min(1, Math.max(0, level)) * (HEAT.length - 1)
  const i = Math.min(HEAT.length - 2, Math.floor(at))
  return mix(HEAT[i], HEAT[i + 1], at - i)
}

/** A rainbow color for `t` (0 to 1). */
function hue(t: number, light = 60, alpha = 1): string {
  return `hsl(${Math.round((((t % 1) + 1) % 1) * 360)} 90% ${light}% / ${alpha})`
}

interface Spark {
  x: number
  y: number
  vx: number
  vy: number
  life: number
  color: string
  size: number
}

interface Drop {
  x: number
  y: number
  speed: number
  length: number
  width: number
  /** Where it lands: near drops lower on the screen. */
  ground: number
  color: string
}

interface Splash {
  x: number
  y: number
  age: number
  size: number
  color: string
}

interface Flake {
  x: number
  y: number
  speed: number
  size: number
  /** Near flakes (1) are bigger, faster and blown further than far ones. */
  depth: number
  /** Where it is in its own side to side swing, how fast and how far it
   * swings, how much the wind moves it, and its own wandering about. */
  phase: number
  sway: number
  reach: number
  catches: number
  wander: number
  color: string
  alpha: number
}

/** Draws the shape styles on a 2D canvas, keeping what some need between
 * frames (the spectrogram's picture, the sparks). */
export class ShapeVisual {
  /** Colors turn slowly (a look's "rainbow"). */
  rainbow = false
  private now = 0
  private history: HTMLCanvasElement | null = null
  private column: ImageData | null = null
  private sparks: Spark[] = []
  private lastDraw = 0
  private scrolled = 0
  /** Terrain: past moments' heights, newest first, and how many rows have
   * gone by (for the checkerboard), the part of a row it has rolled, and
   * the beats' ripples (their ages in seconds). */
  private rows: number[][] = []
  private rowSerial = 0
  private rowRoll = 0
  private ripples: number[] = []
  /** Flyover: each pillar's height now and where the camera has got to (a
   * turn). Beats' ripples are shared with Terrain. */
  private pillars: number[] = []
  private orbit = 0
  /** Rain's lightning (a look's setting). */
  lightning: Lightning = 'hard'
  /** Rain's and Snow's gusts: bars between them (0 for none) and how hard
   * they blow (looks' settings). */
  gustEvery = 1
  gustStrength = 1
  /** Rain and Snow: the drops and flakes falling, rain's splashes, snow's
   * drift, how many are owed since the last frame, and the weights for
   * where they start. */
  private drops: Drop[] = []
  private splashes: Splash[] = []
  private flakes: Flake[] = []
  private drift: number[] = new Array(DRIFT_COLS).fill(0)
  private owed = 0
  private weights: number[] = []
  /** Beats: whether this one was counted, when the last came, and the time
   * between them (the tempo); Rain's last gust and its push; Snow's gust
   * (signed: its side and strength) and how far the wind has followed it. */
  private beatHeld = false
  private beatCount = 0
  private rainGustAt = -Infinity
  private rainPush = 0
  private beatAt = -Infinity
  private beatMs = 500
  private gust = 0
  private gustNow = 0
  /** Lightning: the hardest beat lately, how much flash is left, when it
   * struck, and the bolt's lines as x, y pairs. */
  private beatPeak = 0
  private flash = 0
  private struckAt = -Infinity
  private bolt: number[][] = []

  constructor(
    private ctx: CanvasRenderingContext2D,
    public style: ShapeStyle,
  ) {}

  /** A level's color at `position` (0 to 1) across the picture. */
  private paint(level: number, position: number): string {
    return paint(level, this.rainbow ? this.now / RAINBOW_MS + position * 0.35 : null)
  }

  /** A rainbow color, turned on with the clock when colors rotate. */
  private hue(t: number, light = 60, alpha = 1): string {
    return hue(this.rainbow ? t + this.now / RAINBOW_MS : t, light, alpha)
  }

  draw(sound: Smoother, now: number) {
    this.now = now
    const elapsed = this.lastDraw ? Math.min(0.1, (now - this.lastDraw) / 1000) : 0
    this.lastDraw = now
    const { width, height } = this.ctx.canvas
    // These fade what was there, for trails.
    if (this.style === 'spectrogram') return this.spectrogram(sound, elapsed)
    if (this.style === 'scope') return this.scope(sound)
    if (this.style === 'particles') return this.particles(sound, elapsed)
    this.ctx.clearRect(0, 0, width, height)
    if (this.style === 'wave') return this.wave(sound)
    if (this.style === 'mountain') return this.mountain(sound)
    if (this.style === 'vu') return this.vu(sound)
    if (this.style === 'circle') return this.circle(sound, now)
    if (this.style === 'terrain') return this.terrain(sound, elapsed)
    if (this.style === 'flyover') return this.flyover(sound, elapsed)
    if (this.style === 'rain') return this.rain(sound, elapsed)
    if (this.style === 'snow') return this.snow(sound, elapsed)
    if (this.style === 'ring') return this.ring(sound)
    this.bars(sound)
  }

  private bars(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    // Music keeps most bands well up the scale; squaring gives them room to move.
    const bands = sound.bands.map((b) => b * b)
    const count = bands.length
    if (!count) return
    const gap = (width / count) * GAP
    const barWidth = width / count - gap
    for (let i = 0; i < count; i++) {
      ctx.fillStyle = this.paint(bands[i], i / count)
      const x = i * (barWidth + gap) + gap / 2
      if (this.style === 'mirror') {
        const h = Math.max(barWidth / 2, (height / 2) * bands[i])
        roundRect(ctx, x, height / 2 - h, barWidth, h * 2, barWidth / 2)
      } else {
        const h = Math.max(barWidth, height * 0.85 * bands[i])
        roundRect(ctx, x, height - h, barWidth, h, barWidth / 2)
      }
    }
  }

  private ring(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const bands = sound.bands.map((b) => b * b)
    const count = bands.length
    if (!count) return
    const cx = width / 2
    const cy = height / 2
    const inner = Math.min(width, height) * (0.22 + 0.04 * sound.beat)
    const longest = Math.min(width, height) * 0.26
    // Mirrored, so the two sides meet without a jump.
    const spokes = count * 2
    ctx.lineCap = 'round'
    ctx.lineWidth = ((2 * Math.PI * inner) / spokes) * (1 - GAP)
    for (let i = 0; i < spokes; i++) {
      const band = i < count ? i : spokes - 1 - i
      const angle = (2 * Math.PI * i) / spokes - Math.PI / 2
      const length = inner + 2 + longest * bands[band]
      ctx.strokeStyle = this.paint(bands[band], band / count)
      ctx.beginPath()
      ctx.moveTo(cx + Math.cos(angle) * inner, cy + Math.sin(angle) * inner)
      ctx.lineTo(cx + Math.cos(angle) * length, cy + Math.sin(angle) * length)
      ctx.stroke()
    }
  }

  /** The sound wave itself, across the screen (Android's Wave). */
  private wave(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const points = sound.left.map((l, i) => (l + (sound.right[i] ?? 0)) / 2)
    if (points.length < 2) return
    const middle = height / 2
    const reach = height * 0.45
    ctx.beginPath()
    points.forEach((p, i) => {
      const x = (width * i) / (points.length - 1)
      const y = middle - p * reach
      if (i === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    })
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.lineWidth = Math.max(2, height / 180) * (1 + 1.5 * sound.bass)
    ctx.strokeStyle = this.paint(0.5 + sound.beat / 2, 0)
    ctx.stroke()
  }

  /** Time across, pitch up, loudness as color: the song drawn as it plays,
   * scrolling right to left. */
  private spectrogram(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const rows = sound.fine.length
    if (!rows || !width || !height) return
    if (!this.history || this.history.width !== width || this.history.height !== height) {
      this.history = document.createElement('canvas')
      this.history.width = width
      this.history.height = height
      const fill = this.history.getContext('2d')
      if (fill) {
        fill.fillStyle = 'rgb(0 0 4)'
        fill.fillRect(0, 0, width, height)
      }
      this.column = null
    }
    const picture = this.history.getContext('2d')
    if (!picture) return
    // About ten seconds across the screen.
    this.scrolled += (width / 10) * elapsed
    const step = Math.floor(this.scrolled)
    if (step > 0) {
      this.scrolled -= step
      picture.drawImage(this.history, -step, 0)
      if (!this.column || this.column.width !== step) this.column = picture.createImageData(step, height)
      const data = this.column.data
      for (let y = 0; y < height; y++) {
        // Low notes at the bottom.
        const row = Math.min(rows - 1, Math.floor(((height - 1 - y) / height) * rows))
        const [r, g, b] = heat(sound.fine[row] ?? 0)
        for (let x = 0; x < step; x++) {
          const at = (y * step + x) * 4
          data[at] = r
          data[at + 1] = g
          data[at + 2] = b
          data[at + 3] = 255
        }
      }
      picture.putImageData(this.column, width - step, 0)
    }
    ctx.drawImage(this.history, 0, 0)
  }

  /** Left against right, turned so the middle of the stereo picture is
   * upright: one line for mono, a cloud for wide stereo. Trails fade. */
  private scope(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    ctx.fillStyle = 'rgb(0 0 0 / 0.18)'
    ctx.fillRect(0, 0, width, height)
    const size = Math.min(width, height) * 0.42
    const cx = width / 2
    const cy = height / 2
    ctx.beginPath()
    sound.left.forEach((l, i) => {
      const r = sound.right[i] ?? 0
      const x = cx + ((l - r) / Math.SQRT2) * size * 1.6
      const y = cy - ((l + r) / Math.SQRT2) * size * 1.6
      if (i === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    })
    const color = this.hue(0.75 + sound.slowMid * 0.3, 65 + sound.beat * 25)
    ctx.lineWidth = Math.max(1.5, height / 300)
    ctx.lineJoin = 'round'
    ctx.strokeStyle = color
    ctx.shadowColor = color
    ctx.shadowBlur = 12
    ctx.stroke()
    ctx.shadowBlur = 0
  }

  /** The finer spectrum as a lit range of hills, with its reflection. */
  private mountain(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const rows = sound.fine.map((v) => v * v)
    if (rows.length < 2) return
    const ground = height * 0.68
    const top = ground * 0.92
    const outline = () => {
      ctx.beginPath()
      ctx.moveTo(0, ground)
      rows.forEach((v, i) => ctx.lineTo((width * i) / (rows.length - 1), ground - v * top))
      ctx.lineTo(width, ground)
      ctx.closePath()
    }
    const fill = ctx.createLinearGradient(0, ground - top, 0, ground)
    fill.addColorStop(0, this.hue(0.8 + sound.slowMid * 0.2, 70))
    fill.addColorStop(0.6, this.hue(0.62 + sound.slowBass * 0.15, 45))
    fill.addColorStop(1, this.hue(0.62, 20, 0.6))
    outline()
    ctx.fillStyle = fill
    ctx.fill()
    ctx.lineWidth = 2
    ctx.strokeStyle = `rgb(255 255 255 / ${0.5 + sound.beat * 0.5})`
    ctx.stroke()
    // The reflection, upside down, squashed and faint.
    ctx.save()
    ctx.translate(0, ground)
    ctx.scale(1, -0.5)
    ctx.translate(0, -ground)
    ctx.globalAlpha = 0.25
    outline()
    ctx.fillStyle = fill
    ctx.fill()
    ctx.restore()
  }

  /** Two needle meters, left and right, swinging as real ones do. */
  private vu(sound: Smoother) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const meterWidth = Math.min(width * 0.42, height * 1.1)
    const radius = meterWidth * 0.55
    const sweep = Math.PI / 3
    const at = (share: number) => -Math.PI / 2 - sweep + share * 2 * sweep
    sound.needles.forEach((level, side) => {
      const cx = width / 2 + (side === 0 ? -1 : 1) * (meterWidth / 2 + width * 0.02)
      const cy = height / 2 + radius * 0.45
      ctx.fillStyle = 'rgb(250 238 208 / 0.92)'
      roundRect(ctx, cx - meterWidth / 2, cy - radius * 1.15, meterWidth, radius * 1.35, radius * 0.08)
      // The scale, red at the top end.
      ctx.lineWidth = Math.max(2, radius * 0.025)
      for (const [from, to, color] of [
        [0, 0.75, 'rgb(40 30 20)'],
        [0.75, 1, 'rgb(200 30 30)'],
      ] as const) {
        ctx.beginPath()
        ctx.strokeStyle = color
        ctx.arc(cx, cy, radius * 0.85, at(from), at(to))
        ctx.stroke()
      }
      for (let tick = 0; tick <= 10; tick++) {
        const angle = at(tick / 10)
        ctx.beginPath()
        ctx.strokeStyle = tick >= 8 ? 'rgb(200 30 30)' : 'rgb(40 30 20)'
        ctx.moveTo(cx + Math.cos(angle) * radius * 0.85, cy + Math.sin(angle) * radius * 0.85)
        ctx.lineTo(cx + Math.cos(angle) * radius * 0.95, cy + Math.sin(angle) * radius * 0.95)
        ctx.stroke()
      }
      ctx.fillStyle = 'rgb(40 30 20)'
      ctx.font = `${Math.round(radius * 0.12)}px system-ui, sans-serif`
      ctx.textAlign = 'center'
      ctx.fillText(side === 0 ? 'L' : 'R', cx, cy - radius * 0.35)
      // The needle.
      const angle = at(Math.min(1, Math.max(0, level)))
      ctx.beginPath()
      ctx.strokeStyle = 'rgb(20 15 10)'
      ctx.lineWidth = Math.max(2, radius * 0.018)
      ctx.moveTo(cx, cy)
      ctx.lineTo(cx + Math.cos(angle) * radius, cy + Math.sin(angle) * radius)
      ctx.stroke()
      ctx.beginPath()
      ctx.fillStyle = 'rgb(20 15 10)'
      ctx.arc(cx, cy, radius * 0.05, 0, 2 * Math.PI)
      ctx.fill()
    })
  }

  /** The wave wrapped around a ring that swells with the bass. */
  private circle(sound: Smoother, now: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const points = sound.left.map((l, i) => (l + (sound.right[i] ?? 0)) / 2)
    if (points.length < 2) return
    const cx = width / 2
    const cy = height / 2
    const base = Math.min(width, height) * (0.25 + 0.06 * sound.slowBass + 0.03 * sound.beat)
    const reach = Math.min(width, height) * 0.14
    const turn = now / 8000
    // Around once, then back the same way, so the ends meet.
    const loop = [...points, ...[...points].reverse()]
    for (const [scale, alpha] of [
      [1, 1],
      [0.82, 0.45],
    ] as const) {
      ctx.beginPath()
      loop.forEach((p, i) => {
        const angle = (2 * Math.PI * i) / loop.length + turn
        const r = (base + p * reach) * scale
        const x = cx + Math.cos(angle) * r
        const y = cy + Math.sin(angle) * r
        if (i === 0) ctx.moveTo(x, y)
        else ctx.lineTo(x, y)
      })
      ctx.closePath()
      ctx.lineWidth = Math.max(2, height / 220) * (1 + sound.bass)
      ctx.strokeStyle = this.hue(turn * 0.2 + scale * 0.3, 65, alpha)
      ctx.stroke()
    }
  }

  /** A checkerboard of pillars seen in perspective: bass rises in the
   * middle, treble towards the edges, each moment starts in the front row
   * and rolls away into the distance, and beats send a ripple of light out
   * across it. */
  private terrain(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const cols = TERRAIN_COLS
    const center = (cols - 1) / 2
    const bands = sound.bands
    if (!bands.length) return
    // A new row every so often; the rest roll back smoothly in between.
    this.rowRoll += elapsed / TERRAIN_ROW_SECS
    while (this.rowRoll >= 1 || !this.rows.length) {
      this.rowRoll = this.rows.length ? this.rowRoll - 1 : 0
      const row = Array.from({ length: cols }, (_, c) => {
        const band = Math.round((Math.abs(c - center) / center) * (bands.length - 1))
        const v = bands[band] ?? 0
        return v * v
      })
      this.rows.unshift(row)
      this.rowSerial++
      if (this.rows.length > TERRAIN_ROWS) this.rows.pop()
    }
    // The front row follows the sound as it is now.
    this.rows[0] = this.rows[0].map((was, c) => {
      const band = Math.round((Math.abs(c - center) / center) * (bands.length - 1))
      const v = bands[band] ?? 0
      return Math.max(was * 0.6, v * v)
    })
    if (sound.beat > 0.95 && (this.ripples[0] ?? 1) > 0.15) this.ripples.unshift(0)
    this.ripples = this.ripples.map((age) => age + elapsed).filter((age) => age < 1.6)

    const sky = ctx.createLinearGradient(0, 0, 0, height)
    sky.addColorStop(0, 'rgb(6 4 14)')
    sky.addColorStop(0.32, this.hue(0.72, 14))
    sky.addColorStop(1, 'rgb(4 3 10)')
    ctx.fillStyle = sky
    ctx.fillRect(0, 0, width, height)

    // The front row spans the width at the bottom of the screen; the camera
    // is set high enough for that, looking down into the field.
    const horizon = height * 0.34
    const near = 3
    const focal = (width * 0.52 * near) / (TERRAIN_SEEN / 2)
    const camera = ((height * 0.97 - horizon) * (near - 0.44)) / focal
    const point = (x: number, y: number, z: number): [number, number] => [
      width / 2 + (x * focal) / z,
      horizon + ((camera - y) * focal) / z,
    ]
    const face = (corners: [number, number, number][], color: string) => {
      ctx.beginPath()
      corners.forEach(([x, y, z], i) => {
        const [sx, sy] = point(x, y, z)
        if (i === 0) ctx.moveTo(sx, sy)
        else ctx.lineTo(sx, sy)
      })
      ctx.closePath()
      ctx.fillStyle = color
      ctx.fill()
    }
    // Far rows first; in each row, the outside in, so nearer sides cover.
    const order = Array.from({ length: cols }, (_, c) => c).sort(
      (a, b) => Math.abs(b - center) - Math.abs(a - center),
    )
    for (let r = this.rows.length - 1; r >= 0; r--) {
      const z = near + r + this.rowRoll
      const fog = 1 - (r + this.rowRoll) / (TERRAIN_ROWS + 1)
      const row = this.rows[r]
      for (const c of order) {
        const v = row[c]
        const x = c - center
        const h = 0.06 + v * TERRAIN_HEIGHT
        const [x0, x1, zf, zb] = [x - 0.44, x + 0.44, z - 0.44, z + 0.44]
        const distance = Math.hypot(x, r + this.rowRoll + 1)
        const glow = this.ripples.reduce(
          (sum, age) => sum + Math.exp(-((distance - age * 14) ** 2) / 3) * (1 - age / 1.6),
          0,
        )
        const checker = (c + this.rowSerial - r) % 2 === 0 ? 1 : 0.7
        const light = Math.min(85, (14 + v * 52 + glow * 30) * fog * checker + 4)
        const t = 0.74 - (Math.abs(x) / center) * 0.42
        // The side that faces the middle, then the front, then the top.
        if (x !== 0) {
          const side = x < 0 ? x1 : x0
          face(
            [
              [side, 0, zf],
              [side, 0, zb],
              [side, h, zb],
              [side, h, zf],
            ],
            this.hue(t, light * 0.55),
          )
        }
        face(
          [
            [x0, 0, zf],
            [x1, 0, zf],
            [x1, h, zf],
            [x0, h, zf],
          ],
          this.hue(t, light * 0.8),
        )
        if (h < camera) {
          face(
            [
              [x0, h, zf],
              [x1, h, zf],
              [x1, h, zb],
              [x0, h, zb],
            ],
            this.hue(t, light),
          )
        }
      }
    }
  }

  /** A checkerboard of pillars seen from a helicopter slowly circling
   * it: the middle bounces with the bass, rings further out with higher
   * sounds, each pillar a little its own way, and beats send a ring of light
   * out from the middle. */
  private flyover(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const bands = sound.bands
    if (!bands.length) return
    const size = FLYOVER_SIZE
    const middle = (size - 1) / 2
    const reach = Math.hypot(middle, middle)

    // Heights: up quickly, down gently, from the band each pillar listens to.
    const fall = 2.2 * elapsed
    if (this.pillars.length !== size * size) this.pillars = new Array(size * size).fill(0)
    for (let i = 0; i < size * size; i++) {
      const x = (i % size) - middle
      const z = Math.floor(i / size) - middle
      const out = Math.hypot(x, z) / reach
      // A little wobble per pillar, so areas move rather than whole rings.
      const wobble = Math.sin(x * 1.7 + z * 0.9) * 0.08 + Math.cos(z * 1.3 - x * 0.6) * 0.06
      const at = Math.min(1, Math.max(0, out + wobble))
      const level = bands[Math.round(at * (bands.length - 1))] ?? 0
      const lift = 0.75 + 0.25 * Math.sin(i * 12.9898)
      const target = level * level * lift
      const was = this.pillars[i]
      this.pillars[i] = target > was ? was + (target - was) * 0.6 : Math.max(target, was - fall)
    }
    if (sound.beat > 0.95 && (this.ripples[0] ?? 1) > 0.15) this.ripples.unshift(0)
    this.ripples = this.ripples.map((age) => age + elapsed).filter((age) => age < 1.6)

    // The camera circles, a little higher with the bass.
    this.orbit = (this.orbit + elapsed / FLYOVER_TURN_SECS) % 1
    const angle = this.orbit * 2 * Math.PI
    const distance = size * 0.95
    const lift = size * (0.62 + 0.05 * sound.slowBass)
    const pitch = Math.atan2(lift, distance)
    const [sin, cos, sinP, cosP] = [Math.sin(angle), Math.cos(angle), Math.sin(pitch), Math.cos(pitch)]
    const camera = { x: -distance * sin, y: lift, z: -distance * cos }
    const focal = Math.min(width, height * 1.6) * 0.95
    const point = (x: number, y: number, z: number): [number, number] => {
      const xr = x * cos - z * sin
      const zr = x * sin + z * cos + distance
      const yr = y - lift
      const yc = yr * cosP + zr * sinP
      const zc = Math.max(0.1, -yr * sinP + zr * cosP)
      return [width / 2 + (xr * focal) / zc, height * 0.52 - (yc * focal) / zc]
    }

    const sky = ctx.createLinearGradient(0, 0, 0, height)
    sky.addColorStop(0, 'rgb(4 3 12)')
    sky.addColorStop(0.5, this.hue(0.72, 9))
    sky.addColorStop(1, 'rgb(4 3 10)')
    ctx.fillStyle = sky
    ctx.fillRect(0, 0, width, height)

    const face = (corners: [number, number, number][], color: string) => {
      ctx.beginPath()
      corners.forEach(([x, y, z], i) => {
        const [sx, sy] = point(x, y, z)
        if (i === 0) ctx.moveTo(sx, sy)
        else ctx.lineTo(sx, sy)
      })
      ctx.closePath()
      ctx.fillStyle = color
      ctx.fill()
    }
    // Farthest first, so nearer pillars cover them.
    const far = Array.from({ length: size * size }, (_, i) => {
      const x = (i % size) - middle
      const z = Math.floor(i / size) - middle
      return (x - camera.x) ** 2 + (z - camera.z) ** 2
    })
    const order = Array.from({ length: size * size }, (_, i) => i).sort((a, b) => far[b] - far[a])
    const farthest = Math.sqrt(far[order[0]])
    for (const i of order) {
      const col = i % size
      const row = Math.floor(i / size)
      const x = col - middle
      const z = row - middle
      const v = this.pillars[i]
      const h = 0.05 + v * FLYOVER_HEIGHT
      const [x0, x1, z0, z1] = [x - 0.45, x + 0.45, z - 0.45, z + 0.45]
      const out = Math.hypot(x, z)
      const glow = this.ripples.reduce(
        (sum, age) => sum + Math.exp(-((out - age * 12) ** 2) / 2.5) * (1 - age / 1.6),
        0,
      )
      const fog = 1 - (0.55 * Math.sqrt(far[i])) / farthest
      const checker = (col + row) % 2 === 0 ? 1 : 0.72
      const light = Math.min(85, (12 + v * 55 + glow * 32) * fog * checker + 3)
      const t = 0.76 - (out / reach) * 0.45
      const side = this.hue(t, light * 0.6)
      const front = this.hue(t, light * 0.8)
      // Only the sides that face the camera, then the top.
      if (camera.x > x1) face([[x1, 0, z0], [x1, 0, z1], [x1, h, z1], [x1, h, z0]], side)
      if (camera.x < x0) face([[x0, 0, z0], [x0, 0, z1], [x0, h, z1], [x0, h, z0]], side)
      if (camera.z > z1) face([[x0, 0, z1], [x1, 0, z1], [x1, h, z1], [x0, h, z1]], front)
      if (camera.z < z0) face([[x0, 0, z0], [x1, 0, z0], [x1, h, z0], [x0, h, z0]], front)
      if (camera.y > h) face([[x0, h, z0], [x1, h, z0], [x1, h, z1], [x0, h, z1]], this.hue(t, light))
    }
  }

  /** The beat, for Rain and Snow: whether one just came and whether it
   * starts a bar that gusts (as often as the look says), keeping the tempo
   * for the gusts. */
  private weather(sound: Smoother): { beat: boolean; bar: boolean } {
    const beat = sound.beat > 0.95 && !this.beatHeld
    this.beatHeld = sound.beat > 0.95
    let bar = false
    if (beat) {
      const every = Math.round(this.gustEvery)
      bar = every > 0 && this.beatCount % (BAR_BEATS * every) === 0
      this.beatCount++
      const gap = this.now - this.beatAt
      if (gap >= TEMPO_FASTEST_MS && gap <= TEMPO_SLOWEST_MS) this.beatMs += (gap - this.beatMs) * 0.25
      this.beatAt = this.now
    }
    return { beat, bar }
  }

  /** Overall loudness, 0 to 1, from the two meters. */
  private volume(sound: Smoother): number {
    return Math.min(1, ((sound.needles[0] ?? 0) + (sound.needles[1] ?? 0)) / 2)
  }

  /** Picks where drops or flakes start (0 to 1, low notes on the left) and
   * how busy the sound is there (0 to 1): mostly where it's strongest
   * against the rest, hardly any where it's quiet. */
  private placer(bands: number[]): () => { position: number; busy: number } {
    const count = bands.length
    if (!count) return () => ({ position: Math.random(), busy: 0 })
    let low = Infinity
    let high = 0
    for (const b of bands) {
      low = Math.min(low, b)
      high = Math.max(high, b)
    }
    const spread = Math.max(0.05, high - low)
    const weights = this.weights
    weights.length = count
    let total = 0
    for (let i = 0; i < count; i++) {
      const busy = (bands[i] - low) / spread
      weights[i] = 0.03 + busy * busy * busy
      total += weights[i]
    }
    return () => {
      let pick = Math.random() * total
      let i = 0
      for (; i < count - 1; i++) {
        pick -= weights[i]
        if (pick <= 0) break
      }
      return { position: (i + Math.random()) / count, busy: (bands[i] - low) / spread }
    }
  }

  /** Rain's lightning: on the hardest beats, as often as the look allows,
   * a flash of the sky with two flickers and a jagged bolt. */
  private lightningFor(sound: Smoother, beat: boolean, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const scale = Math.min(width, height)
    this.beatPeak = Math.max(0, this.beatPeak - STRIKE_FADE * elapsed)
    if (beat) {
      if (this.lightning !== 'off') {
        const [gap, harderGap] = STRIKE_GAPS[this.lightning]
        const since = this.now - this.struckAt
        const top = sound.bass >= this.beatPeak - STRIKE_NEAR && since > gap
        const harder = sound.bass > this.beatPeak + STRIKE_RISE && since > harderGap
        if (top || harder) {
          this.flash = 1
          this.struckAt = this.now
          this.bolt = makeBolt(width, height)
        }
      }
      this.beatPeak = Math.max(this.beatPeak, sound.bass)
    }
    this.flash = Math.max(0, this.flash - elapsed / FLASH_SECS)
    if (this.flash <= 0) return
    // A bright strike, a dip, a second flicker, then it fades.
    const t = 1 - this.flash
    const flicker = t < 0.12 ? 1 : t < 0.22 ? 0.3 : t < 0.32 ? 0.85 : (1 - t) * 0.9
    ctx.fillStyle = `rgb(200 215 255 / ${0.35 * flicker})`
    ctx.fillRect(0, 0, width, height)
    ctx.lineJoin = 'round'
    ctx.lineCap = 'round'
    for (const [wide, light] of [
      [scale * 0.012, 0.25],
      [scale * 0.004, 1],
    ]) {
      ctx.strokeStyle = `rgb(235 240 255 / ${light * flicker})`
      ctx.lineWidth = wide
      for (const line of this.bolt) {
        ctx.beginPath()
        ctx.moveTo(line[0], line[1])
        for (let i = 2; i < line.length; i += 2) ctx.lineTo(line[i], line[i + 1])
        ctx.stroke()
      }
    }
  }

  /** A drop's color: blue grey, or the rainbow by pitch when colors turn;
   * brighter where the sound is busy. */
  private rainColor(position: number, depth: number, busy: number): string {
    const alpha = (0.25 + depth * 0.5) * (0.55 + 0.45 * busy)
    if (this.rainbow) return this.hue(position * 0.8 + 0.55, 50 + depth * 15 + busy * 15, alpha)
    return `hsl(${Math.round(200 + position * 40)} 35% ${Math.round(50 + depth * 20 + busy * 15)}% / ${alpha})`
  }

  /** Rain falling harder as the music gets louder, mostly where the sound
   * is busiest (low notes on the left, high on the right), heavier drops
   * when loud, always leaning one way with a gust on each bar that leans it
   * further for a moment, splashing along the bottom, and lightning on the
   * hardest beats. */
  private rain(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const scale = Math.min(width, height)
    const { beat, bar } = this.weather(sound)
    if (bar) {
      this.rainGustAt = this.now
      this.rainPush = gustPush()
    }
    const gustAge = (this.now - this.rainGustAt) / (this.beatMs * GUST_BEATS)
    const wind = RAIN_LEAN + (gustAge < 1 ? RAIN_GUST * this.gustStrength * this.rainPush * Math.sin(Math.PI * gustAge) : 0)
    this.lightningFor(sound, beat, elapsed)

    // A drizzle when quiet, a downpour when loud, a burst on each beat.
    const loud = average(sound.bands)
    const size = 0.55 + this.volume(sound) * 1.3
    const place = this.placer(sound.bands)
    this.owed += elapsed * (30 + loud * loud * 1400) + (beat ? 40 : 0)
    while (this.owed >= 1 && this.drops.length < RAIN_MOST) {
      this.owed -= 1
      const { position, busy } = place()
      const depth = 0.35 + Math.random() * 0.65
      const length = height * (0.025 + Math.random() * 0.03) * (0.5 + depth) * size * (0.8 + 0.4 * busy)
      const ground = height * (0.86 + depth * 0.12)
      this.drops.push({
        // Started upwind, so it lands near its place.
        x: position * width - wind * (ground + length),
        y: -length,
        speed: height * (0.9 + Math.random() * 0.4) * (0.6 + depth * 0.6) * (1 + sound.slowBass * 0.5),
        length,
        width: Math.max(1, scale * 0.0012 * (0.5 + depth) * size),
        ground,
        color: this.rainColor(position, depth, busy),
      })
    }
    if (this.drops.length >= RAIN_MOST) this.owed = 0

    ctx.lineCap = 'round'
    this.drops = this.drops.filter((drop) => {
      drop.y += drop.speed * elapsed
      drop.x += drop.speed * elapsed * wind
      if (drop.y >= drop.ground) {
        if (this.splashes.length < 400) {
          this.splashes.push({ x: drop.x, y: drop.ground, age: 0, size: drop.width * 12, color: drop.color })
        }
        return false
      }
      ctx.strokeStyle = drop.color
      ctx.lineWidth = drop.width
      ctx.beginPath()
      ctx.moveTo(drop.x - wind * drop.length, drop.y - drop.length)
      ctx.lineTo(drop.x, drop.y)
      ctx.stroke()
      return true
    })

    // Splashes: a ring spreading out flat, fading as it goes.
    ctx.lineWidth = Math.max(1, scale * 0.0015)
    this.splashes = this.splashes.filter((splash) => {
      splash.age += elapsed
      const t = splash.age / SPLASH_SECS
      if (t >= 1) return false
      const across = splash.size * (0.3 + t)
      ctx.globalAlpha = (1 - t) * 0.8
      ctx.strokeStyle = splash.color
      ctx.beginPath()
      ctx.ellipse(splash.x, splash.y, across, across * 0.28, 0, 0, 2 * Math.PI)
      ctx.stroke()
      return true
    })
    ctx.globalAlpha = 1
  }

  /** A flake's color: white with a touch of blue, or soft rainbow tints by
   * pitch when colors turn. */
  private snowColor(position: number, depth: number): string {
    if (this.rainbow) return this.hue(position * 0.8 + 0.55, 78 + depth * 10)
    return `hsl(210 40% ${Math.round(86 + depth * 12)}%)`
  }

  /** Snow drifting down, more as the music gets louder and mostly where
   * the sound is busiest, bigger flakes when loud, always drifting one way
   * with a gust from a random side on each bar, each flake swinging and
   * wandering in its own way, twinkling with the high notes, and building a drift along the
   * bottom that melts when it's quiet. */
  private snow(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    const scale = Math.min(width, height)
    const { bar } = this.weather(sound)
    if (bar) this.gust = gustPush() * Math.min(1, 0.4 + sound.bass)
    this.gust *= Math.exp(-elapsed * 1.2)
    // The wind follows the gust smoothly, so the snow turns rather than
    // jumps.
    this.gustNow += (this.gust - this.gustNow) * Math.min(1, elapsed * 3)
    const loud = average(sound.bands)
    const size = 0.55 + this.volume(sound) * 1.3
    const place = this.placer(sound.bands)

    this.owed += elapsed * (6 + loud * loud * 320)
    while (this.owed >= 1 && this.flakes.length < SNOW_MOST) {
      this.owed -= 1
      const { position, busy } = place()
      const depth = 0.3 + Math.random() * 0.7
      const radius = scale * (0.0025 + Math.random() * 0.004) * (0.5 + depth) * size * (0.8 + 0.4 * busy)
      this.flakes.push({
        x: position * width,
        y: -radius,
        speed: height * (0.05 + Math.random() * 0.05) * (0.5 + depth),
        size: radius,
        depth,
        phase: Math.random() * 2 * Math.PI,
        sway: 0.4 + Math.random() * 1.6,
        reach: scale * (0.01 + Math.random() * 0.04) * depth,
        catches: 0.5 + Math.random(),
        wander: 0,
        color: this.snowColor(position, depth),
        alpha: (0.35 + depth * 0.55) * (0.6 + 0.4 * busy),
      })
    }
    if (this.flakes.length >= SNOW_MOST) this.owed = 0

    // The drift melts, faster when it's quiet, and settles into a smooth
    // bank.
    const drift = this.drift
    const melt = elapsed * (MELT + MELT_QUIET * (1 - loud))
    for (let i = 0; i < DRIFT_COLS; i++) drift[i] = Math.max(0, drift[i] - melt)
    const settle = Math.min(1, elapsed * 2)
    for (let i = 1; i < DRIFT_COLS - 1; i++) drift[i] += ((drift[i - 1] + drift[i + 1]) / 2 - drift[i]) * settle
    const surface = (x: number) => {
      const col = Math.min(DRIFT_COLS - 1, Math.max(0, Math.floor((x / width) * DRIFT_COLS)))
      return { col, y: height * (1 - drift[col]) }
    }

    const blow = height * (SNOW_LEAN + this.gustNow * SNOW_GUST * this.gustStrength)
    const twinkle = Math.min(1, sound.treble * 1.2)
    this.flakes = this.flakes.filter((flake) => {
      flake.y += flake.speed * elapsed
      flake.phase += flake.sway * elapsed
      // Each wanders a little of its own accord, easing back to the wind
      // (steps by the square root of the time, so any frame rate wanders
      // alike).
      flake.wander = (flake.wander + (Math.random() - 0.5) * scale * 0.8 * Math.sqrt(elapsed)) * Math.exp(-elapsed)
      const blown = blow * flake.catches * (0.4 + flake.depth * 0.6)
      flake.x += (blown + flake.wander + Math.cos(flake.phase) * flake.reach) * elapsed
      // Blown off one side, it comes back on the other.
      if (flake.x < -flake.size) flake.x += width + flake.size * 2
      else if (flake.x > width + flake.size) flake.x -= width + flake.size * 2
      // Near flakes settle on the drift; far ones melt before the bottom.
      if (flake.depth > 0.6) {
        const { col, y } = surface(flake.x)
        if (flake.y >= y) {
          const add = (flake.size / height) * 1.5
          for (const at of [col - 1, col, col + 1]) {
            if (at >= 0 && at < DRIFT_COLS) drift[at] = Math.min(DRIFT_MOST, drift[at] + add)
          }
          return false
        }
      } else if (flake.y >= height * (0.8 + flake.depth * 0.25)) {
        return false
      }
      const shine = 1 - twinkle * 0.5 + twinkle * 0.5 * Math.sin(this.now / 90 + flake.phase * 7)
      ctx.globalAlpha = Math.min(1, flake.alpha * shine)
      ctx.fillStyle = flake.color
      ctx.beginPath()
      ctx.arc(flake.x, flake.y, flake.size, 0, 2 * Math.PI)
      ctx.fill()
      return true
    })

    // The drift: a soft white bank along the bottom.
    ctx.globalAlpha = 0.9
    const bank = ctx.createLinearGradient(0, height * (1 - DRIFT_MOST), 0, height)
    bank.addColorStop(0, this.rainbow ? this.hue(0.6, 88) : 'hsl(210 40% 96%)')
    bank.addColorStop(1, this.rainbow ? this.hue(0.7, 70) : 'hsl(215 30% 78%)')
    ctx.fillStyle = bank
    ctx.beginPath()
    ctx.moveTo(0, height)
    for (let i = 0; i < DRIFT_COLS; i++) ctx.lineTo(((i + 0.5) / DRIFT_COLS) * width, height * (1 - drift[i]))
    ctx.lineTo(width, height * (1 - drift[DRIFT_COLS - 1]))
    ctx.lineTo(width, height)
    ctx.closePath()
    ctx.fill()
    ctx.globalAlpha = 1
  }

  /** Sparks thrown out from the middle, a burst on every beat, colored by
   * pitch. */
  private particles(sound: Smoother, elapsed: number) {
    const ctx = this.ctx
    const { width, height } = ctx.canvas
    ctx.fillStyle = 'rgb(0 0 0 / 0.22)'
    ctx.fillRect(0, 0, width, height)
    const scale = Math.min(width, height)
    const count = Math.round(sound.bass * 4 + (sound.beat > 0.95 ? 60 : 0))
    const bands = Math.max(1, sound.bands.length)
    for (let i = 0; i < count && this.sparks.length < 1500; i++) {
      const band = Math.floor(Math.random() * bands)
      const angle = Math.random() * 2 * Math.PI
      const speed = scale * (0.15 + Math.random() * 0.5) * (0.5 + (sound.bands[band] ?? 0))
      this.sparks.push({
        x: width / 2,
        y: height / 2,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        life: 1,
        color: this.hue((band / bands) * 0.8 + 0.55, 65),
        size: scale * (0.003 + Math.random() * 0.006) * (1 + sound.treble),
      })
    }
    this.sparks = this.sparks.filter((spark) => {
      spark.x += spark.vx * elapsed
      spark.y += spark.vy * elapsed
      spark.vx *= 1 - 0.6 * elapsed
      spark.vy *= 1 - 0.6 * elapsed
      spark.life -= elapsed * 0.6
      if (spark.life <= 0) return false
      ctx.globalAlpha = spark.life
      ctx.fillStyle = spark.color
      ctx.beginPath()
      ctx.arc(spark.x, spark.y, spark.size, 0, 2 * Math.PI)
      ctx.fill()
      return true
    })
    ctx.globalAlpha = 1
  }
}

/** A jagged bolt from somewhere along the top, with a branch or two, each
 * line as x, y pairs. */
function makeBolt(width: number, height: number): number[][] {
  const step = height * 0.05
  const main: number[] = []
  let x = width * (0.15 + Math.random() * 0.7)
  let y = 0
  const bottom = height * (0.55 + Math.random() * 0.3)
  while (y < bottom) {
    main.push(x, y)
    x += (Math.random() - 0.5) * width * 0.06
    y += step * (0.6 + Math.random() * 0.8)
  }
  main.push(x, y)
  const lines = [main]
  const branches = 1 + Math.floor(Math.random() * 2)
  for (let b = 0; b < branches && main.length > 6; b++) {
    const at = 2 + Math.floor(Math.random() * (main.length / 2 - 3))
    let bx = main[at * 2]
    let by = main[at * 2 + 1]
    const side = Math.random() < 0.5 ? -1 : 1
    const branch = [bx, by]
    for (let i = 0; i < 4 + Math.floor(Math.random() * 3); i++) {
      bx += side * width * (0.01 + Math.random() * 0.03)
      by += step * (0.4 + Math.random() * 0.6)
      branch.push(bx, by)
    }
    lines.push(branch)
  }
  return lines
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath()
  ctx.roundRect(x, y, w, h, Math.min(r, h / 2))
  ctx.fill()
}
