// The screen's side of the MilkDrop frame (`milkdrop.html`, which runs the
// presets sealed off from everything): tells it which preset to show and
// passes it the sound. See `src/milkdrop/protocol.ts`.

import type { FromMilk, ToMilk } from "../milkdrop/protocol";

/** DJINN's own presets, by name (the files are bundled in the frame). */
export const OWN_PRESETS: string[] = Object.keys(
  import.meta.glob("../milkdrop/presets/*.milk"),
)
  .map((path) => path.replace(/^.*\/(.+)\.milk$/, "$1"))
  .sort();

/** Seconds a preset fades into the next. */
const BLEND = 2.5;

/** Every sample from a levels event's `p`. */
export function decodePcm(p: string): Uint8Array {
  const raw = atob(p);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

export class MilkVisual {
  private ready = false;
  private wanted: { id: string; text?: string } | null = null;
  /** Called when the frame can't show a preset. */
  onFailed: (id: string, error: string) => void = () => {};
  private listener = (e: MessageEvent<FromMilk>) => {
    if (e.source !== this.frame.contentWindow) return;
    const m = e.data;
    if (m?.milk === "ready") {
      this.ready = true;
      if (this.wanted) this.send({ milk: "preset", ...this.wanted, blend: 0 });
    } else if (m?.milk === "failed") {
      console.warn(`The MilkDrop preset ${m.id} won't run:`, m.error);
      this.onFailed(m.id, m.error);
    }
  };

  constructor(private frame: HTMLIFrameElement) {
    window.addEventListener("message", this.listener);
  }

  private send(message: ToMilk) {
    // The frame's origin is its own (sandboxed), so it can't be named here.
    this.frame.contentWindow?.postMessage(message, "*");
  }

  /** Shows a preset: DJINN's own by name, or an added one by its text. */
  show(id: string, text?: string) {
    this.wanted = { id, text };
    if (this.ready) this.send({ milk: "preset", id, text, blend: BLEND });
  }

  /** What's heard now (null for silence), scaled by the look's intensity. */
  hear(pcm: Uint8Array | null, gain: number) {
    if (this.ready) this.send({ milk: "sound", pcm, gain });
  }

  close() {
    window.removeEventListener("message", this.listener);
  }
}
