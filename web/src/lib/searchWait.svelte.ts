// When a search box searches (Admin > Stats > Searches, "When to search"):
// after typing stops for the house's wait, or only on Enter or the Search
// button when the wait is 0. Slow typers otherwise send every half-typed
// word to the search history, the log and the AI reader.
import { api } from './api'

/** "As you type" before the setting existed, and the wait until it's read. */
const FALLBACK_MS = 1000

export const searchWait = $state({ ms: FALLBACK_MS })
let asked = false

function loadSearchWait() {
  if (asked) return
  asked = true
  api
    .searchWait()
    .then((r) => (searchWait.ms = r.wait_ms))
    .catch(() => (asked = false))
}

/** What a search box has typed, and the part that is ready to search. */
export class SearchEntry {
  /** The words to search for; the screen searches whenever this changes. */
  ready = $state('')

  /** `initial` is a search coming back from another screen: shown at once. */
  constructor(initial: string) {
    this.ready = initial.trim()
    loadSearchWait()
  }

  /** Only on Enter or the Search button. */
  get onEnter() {
    return searchWait.ms <= 0
  }

  /** Call from an effect with the box's text; returns the effect's cleanup.
   * Emptying the box clears at once. */
  typed(text: string): (() => void) | undefined {
    const q = text.trim()
    if (!q) {
      this.ready = ''
      return
    }
    if (q === this.ready || searchWait.ms <= 0) return
    const timer = setTimeout(() => (this.ready = q), searchWait.ms)
    return () => clearTimeout(timer)
  }

  /** Enter or the Search button: search now. */
  now(text: string) {
    this.ready = text.trim()
  }

  /** Typed words not searched yet while only Enter searches. */
  waiting(text: string) {
    return this.onEnter && !!text.trim() && text.trim() !== this.ready
  }
}

/** Before asking the AI reader about words the phrase reader didn't know:
 * with a short wait, a little longer, so it isn't asked mid-word. */
export function askDelay(): number {
  const ms = searchWait.ms
  return ms > 0 && ms < 750 ? 750 - ms : 0
}
