// Searching songs by their words: the Lyrics mode of both search screens.
import { api } from './api'
import type { LyricHit } from './types'

export type SearchMode = 'all' | 'lyrics'

/** Songs asked for at first, and each Show more adds as many. */
const PAGE = 50

/** The mode a search screen remembers for this tab, under `key`. */
export function rememberedMode(key: string): SearchMode {
  try {
    return sessionStorage.getItem(key) === 'lyrics' ? 'lyrics' : 'all'
  } catch {
    return 'all'
  }
}

export function rememberMode(key: string, mode: SearchMode) {
  try {
    sessionStorage.setItem(key, mode)
  } catch {
    // Private browsing: the mode just isn't remembered.
  }
}

/** Words the way the server splits them, without accents, for lighting
 * the ones typed. */
const fold = (word: string) =>
  word
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()

/** A line cut into words and what's between, each word marked when it's
 * one typed (the last typed word may be the start of one). */
export function lyricPieces(line: string, query: string): { text: string; hit: boolean }[] {
  const typed = query.split(/[^\p{L}\p{N}]+/u).filter(Boolean).map(fold)
  const last = typed.length - 1
  const pieces = line
    .split(/([\p{L}\p{N}]+)/u)
    .filter((text) => text !== '')
    .map((text) => {
      const word = fold(text)
      const hit =
        /[\p{L}\p{N}]/u.test(text) &&
        typed.some((w, i) => (i === last ? word.startsWith(w) : word === w))
      return { text, hit }
    })
  // Lit words with only spaces between them light up as one stretch.
  const joined: { text: string; hit: boolean }[] = []
  pieces.forEach((piece, i) => {
    const between = !piece.hit && /^\s+$/.test(piece.text) && pieces[i - 1]?.hit && pieces[i + 1]?.hit
    const hit = piece.hit || !!between
    const prev = joined[joined.length - 1]
    if (prev && prev.hit === hit) prev.text += piece.text
    else joined.push({ text: piece.text, hit })
  })
  return joined
}

/** One screen's lyrics search: songs as the words are typed, more on ask. */
export class LyricSearch {
  hits = $state<LyricHit[]>([])
  more = $state(false)
  /** The party mode that's on hid some that matched. */
  hidden = $state(false)
  loading = $state(false)
  error = $state('')
  /** What the hits are for. */
  query = $state('')
  private latest = 0

  /** Searches for `q` (empty clears); call as the words change. */
  async find(q: string, limit = PAGE) {
    const id = ++this.latest
    if (!q.trim()) {
      this.hits = []
      this.more = false
      this.query = ''
      return
    }
    this.loading = true
    try {
      const found = await api.searchLyrics(q, limit)
      if (id !== this.latest) return
      this.hits = found.hits
      this.more = found.more
      this.hidden = !!found.hidden
      this.query = q
      this.error = ''
    } catch (e) {
      if (id === this.latest) this.error = e instanceof Error ? e.message : String(e)
    } finally {
      if (id === this.latest) this.loading = false
    }
  }

  showMore() {
    void this.find(this.query, this.hits.length + PAGE)
  }
}
