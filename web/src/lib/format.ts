import { t } from './i18n.svelte'
export function duration(ms: number | null | undefined): string {
  if (ms == null || ms < 0) return ''
  const total = Math.floor(ms / 1000)
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${m}:${s.toString().padStart(2, '0')}`
}

/** "Artist · Album" with whatever parts exist. */
export function byline(artist: string | null, album?: string | null): string {
  return [artist, album].filter(Boolean).join(' · ')
}

/** A name as sorted: a leading "The", "A", or "An" doesn't count (the
 * server sorts the same way). */
export function sortName(name: string): string {
  return name.replace(/^(the|an|a)\s+/i, '').toLocaleLowerCase()
}

export const byName = <T>(key: (item: T) => string) => (a: T, b: T) =>
  sortName(key(a)).localeCompare(sortName(key(b)))

/** "Firefox on Windows" from a user agent, or the raw text. */
export function deviceName(agent: string | null): string {
  if (!agent) return t('fmt.unknown_device')
  const browser = /Edg\//.test(agent)
    ? 'Edge'
    : /Firefox\//.test(agent)
      ? 'Firefox'
      : /Chrome\//.test(agent)
        ? 'Chrome'
        : /Safari\//.test(agent)
          ? 'Safari'
          : null
  const system = /iPhone|iPad/.test(agent)
    ? t('fmt.iphone')
    : /Android/.test(agent)
      ? 'Android'
      : /Windows/.test(agent)
        ? 'Windows'
        : /Mac OS X/.test(agent)
          ? 'Mac'
          : /Linux/.test(agent)
            ? 'Linux'
            : null
  if (browser && system) return t('fmt.on', { browser, system })
  return browser ?? system ?? agent.slice(0, 60)
}

/** A search as a playlist's name: spaces tidied, first letter capital,
 * short enough for any playlist. */
export function playlistName(search: string): string {
  const name = search.trim().replace(/\s+/g, ' ').slice(0, 60)
  return name.charAt(0).toLocaleUpperCase() + name.slice(1)
}

/** A genre as the server matches it: lowercase, curly quotes straight,
 * dashes, underscores and slashes as spaces, single spaces. The same as
 * `vibe::normalize` on the server. */
export function genreKey(name: string): string {
  return name
    .toLowerCase()
    .replace(/[’‘`]/g, "'")
    .replace(/[-_/]/g, ' ')
    .split(/\s+/)
    .filter(Boolean)
    .join(' ')
}
