// Genres typed by hand (Edit Tags, Edit Album, the Library Editor's Database
// side) are read against DJINN's genre list: other names are filed under
// their genre ("goth" is Gothic rock), and a word the list doesn't know is
// only kept when the admin says so, after which it waits in Album Info
// Sources' Words Not on the Genre List to be given a genre.
import { api } from './api'
import { t } from './i18n.svelte'

/** The genre list's names, broad genres first, loaded once. */
export const genreNames = $state<{ list: string[] }>({ list: [] })
let loading: Promise<void> | null = null

export function loadGenreNames() {
  loading ??= api
    .genreWords()
    .then((w) => {
      genreNames.list = w.names
    })
    .catch(() => {
      loading = null
    })
  return loading
}

/** The `<datalist>` id every genre box points at. */
export const GENRE_LIST_ID = 'djinn-genre-names'

/**
 * `text` with each word the genre list knows under its genre, or null when
 * the admin chose not to keep a word the list doesn't know. Empty stays
 * empty.
 */
export async function settleGenres(text: string): Promise<string | null> {
  if (!text.trim()) return text
  const checks = await api.checkGenres(text)
  const out: string[] = []
  const unknown: string[] = []
  for (const c of checks) {
    const names = c.genre ? c.genre.split(', ') : c.left_out ? [] : [c.word]
    if (!c.genre && !c.left_out) unknown.push(c.word)
    for (const name of names) {
      if (!out.some((o) => o.toLowerCase() === name.toLowerCase())) out.push(name)
    }
  }
  if (unknown.length && !confirm(t('gnr.unknown_q', { words: unknown.join(', '), n: unknown.length }))) return null
  return out.join(', ')
}
