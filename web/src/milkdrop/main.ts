// The MilkDrop frame: draws presets with Butterchurn from the sound the
// visualizer screen sends (see `protocol.ts`). DJINN's own presets are
// bundled here; added ones arrive as text and are converted on the spot.
import butterchurnModule from "butterchurn";
import converterModule from "milkdrop-preset-converter";
import type { FromMilk, ToMilk } from "./protocol";
import { bracketPreset } from "./bracket";

// Both are older bundles whose exports may sit one level down.
const unwrap = <T>(module: T): T =>
  ((module as { default?: T }).default ?? module) as T;
const butterchurn =
  "createVisualizer" in butterchurnModule
    ? butterchurnModule
    : unwrap(butterchurnModule);
const converter =
  "convertPreset" in converterModule
    ? converterModule
    : unwrap(converterModule);

const OWN = import.meta.glob("./presets/*.milk", {
  eager: true,
  query: "?raw",
  import: "default",
}) as Record<string, string>;
const own = (id: string) => OWN[`./presets/${id}.milk`];

const SAMPLES = 1024;
const canvas = document.getElementById("milk") as HTMLCanvasElement;
const audio = new AudioContext();
const scale = Math.min(window.devicePixelRatio || 1, 2);
// Butterchurn draws at the canvas's own size, which the page sets.
const sizeCanvas = () => {
  canvas.width = Math.max(1, Math.round(window.innerWidth * scale));
  canvas.height = Math.max(1, Math.round(window.innerHeight * scale));
};
sizeCanvas();
const visualizer = butterchurn.createVisualizer(audio, canvas, {
  width: window.innerWidth,
  height: window.innerHeight,
  pixelRatio: scale,
  textureRatio: 1,
});

const mono = new Uint8Array(SAMPLES);
const left = new Uint8Array(SAMPLES).fill(128);
const right = new Uint8Array(SAMPLES).fill(128);

function hear(pcm: Uint8Array | null, gain: number) {
  for (let i = 0; i < SAMPLES; i++) {
    const l = pcm ? 128 + (pcm[i] - 128) * gain : 128;
    const r = pcm ? 128 + (pcm[SAMPLES + i] - 128) * gain : 128;
    left[i] = Math.max(0, Math.min(255, Math.round(l)));
    right[i] = Math.max(0, Math.min(255, Math.round(r)));
    mono[i] = (left[i] + right[i]) >> 1;
  }
}

const say = (message: FromMilk) => window.parent.postMessage(message, "*");

/** Converted presets, kept: converting takes a moment. */
const converted = new Map<string, object>();
let wanted = "";

async function show(id: string, text: string | undefined, blend: number) {
  wanted = id;
  try {
    let preset = converted.get(id);
    if (!preset) {
      const source = text ?? own(id);
      if (!source) throw new Error("no such preset");
      preset = await converter.convertPreset(bracketPreset(source));
      converted.set(id, preset);
    }
    if (wanted !== id) return;
    visualizer.loadPreset(preset, blend);
    say({ milk: "shown", id });
  } catch (e) {
    say({
      milk: "failed",
      id,
      error: e instanceof Error ? e.message : String(e),
    });
  }
}

window.addEventListener("message", (e: MessageEvent<ToMilk>) => {
  if (e.source !== window.parent) return;
  const m = e.data;
  if (m?.milk === "preset") void show(m.id, m.text, m.blend);
  else if (m?.milk === "sound") hear(m.pcm, m.gain);
});

function fit() {
  sizeCanvas();
  visualizer.setRendererSize(window.innerWidth, window.innerHeight);
}
window.addEventListener("resize", fit);

const loop = () => {
  requestAnimationFrame(loop);
  visualizer.render({
    audioLevels: {
      timeByteArray: mono,
      timeByteArrayL: left,
      timeByteArrayR: right,
    },
  });
};
requestAnimationFrame(loop);
say({ milk: "ready" });
