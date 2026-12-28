// The library editor's imports: the list, each one's changes still waiting
// to be approved, and what the automatic look-up found. Kept apart from the
// page, and in this browser, so switching to another tab, another side of
// the editor or closing the window loses nothing and looks nothing up twice.
import { untrack } from 'svelte'
import { api } from './api'
import { autoMatch } from './autoMatch'
import { unlocked } from './protected.svelte'
import type { EditorCoreField, EditorField, EditorImport, EditorSong } from './types'

/** Changes waiting, by song and field. */
export type Waiting = Record<number, Partial<Record<EditorField, string>>>
type AutoState = 'looking' | 'matched' | 'none'
type Found = { album: string; artist: string; changed: boolean }

const KEY = 'djinn.editor.imports'

interface Kept {
  waiting: Record<number, Waiting>
  auto: Record<number, AutoState>
  found: Record<number, Found>
  /** When each import was started: a number used again is another import. */
  started: Record<number, number>
  open: number | null
  importMode: boolean
}

function read(): Partial<Kept> {
  try {
    return (JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Kept>) ?? {}
  } catch {
    return {}
  }
}

const before = read()

class ImportDesk {
  /** By artist, then album. */
  imports = $state.raw<EditorImport[]>([])
  waiting = $state.raw<Record<number, Waiting>>(before.waiting ?? {})
  auto = $state.raw<Record<number, AutoState>>(before.auto ?? {})
  /** What each matched import was matched to. */
  found = $state.raw<Record<number, Found>>(before.found ?? {})
  started = $state.raw<Record<number, number>>(before.started ?? {})
  /** The import that was open last. */
  open = $state.raw<number | null>(before.open ?? null)
  /** The editor was left on Import. */
  importMode = $state.raw(before.importMode ?? false)
}
export const desk = new ImportDesk()

/** Look-ups that broke off: tried again the next time the editor opens. */
const brokeOff = new Set<number>()

function save() {
  const kept: Kept = {
    waiting: desk.waiting,
    auto: Object.fromEntries(Object.entries(desk.auto).filter(([b, s]) => s !== 'looking' && !brokeOff.has(Number(b)))),
    found: desk.found,
    started: desk.started,
    open: desk.open,
    importMode: desk.importMode,
  }
  try {
    localStorage.setItem(KEY, JSON.stringify(kept))
  } catch {
    // Kept only until the window closes.
  }
}
let saveSoon: ReturnType<typeof setTimeout> | undefined
$effect.root(() => {
  $effect(() => {
    void [desk.waiting, desk.auto, desk.found, desk.started, desk.open, desk.importMode]
    clearTimeout(saveSoon)
    saveSoon = setTimeout(save, 300)
  })
})
window.addEventListener('pagehide', () => saveSoon !== undefined && save())

export function setWaiting(batch: number, changes: Waiting) {
  untrack(() => {
    const { [batch]: _old, ...rest } = desk.waiting
    desk.waiting = Object.keys(changes).length ? { ...rest, [batch]: changes } : rest
  })
}

const names = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true })
const sortName = (name: string | null) => (name ?? '').trim().replace(/^the\s+/i, '')
/** Names in order, the nameless last. */
const byName = (a: string | null, b: string | null) =>
  Number(!sortName(a)) - Number(!sortName(b)) || names.compare(sortName(a), sortName(b))

/** Asks for the imports waiting. `mine`: songs were just taken out of one
 * here, which can change when it seems to have started. */
export async function loadDesk(mine = false) {
  const list = await api.editorImports()
  list.sort((a, b) => byName(a.artist, b.artist) || byName(a.album, b.album) || a.batch - b.batch)
  const same = new Set(
    list.filter((i) => mine || (desk.started[i.batch] ?? i.started_at) === i.started_at).map((i) => i.batch),
  )
  const only = <T>(all: Record<number, T>): Record<number, T> =>
    Object.fromEntries(Object.entries(all).filter(([b]) => same.has(Number(b))))
  desk.waiting = only(desk.waiting)
  desk.auto = only(desk.auto)
  desk.found = only(desk.found)
  desk.started = Object.fromEntries(list.map((i) => [i.batch, i.started_at]))
  desk.imports = list
}

/** A song's tag as its waiting file has it. */
export function fileValue(song: EditorSong, field: EditorField): string {
  if (field.startsWith('x:')) return song.file?.extra?.[field.slice(2)] ?? ''
  const value = song.file?.[field as EditorCoreField]
  return value === null || value === undefined ? '' : String(value)
}

/** The open grid, so what's found for the import it shows lands there. */
interface Grid {
  batch: () => number | null
  changes: () => Waiting
  put: (changes: Waiting) => void
  reload: () => Promise<void>
}
let grid: Grid | null = null
/** Joins the grid on the page to the look-ups; returns how to leave. */
export function joinGrid(mine: Grid): () => void {
  grid = mine
  return () => {
    if (grid === mine) grid = null
  }
}

// --- The automatic look-up: every import is looked up in the background,
// one at a time, and only a complete match (see autoMatch) fills its tags,
// as waiting changes. Changes made by hand meanwhile stay.

export async function lookUp(batch: number, list: EditorSong[] | null = null) {
  if (desk.auto[batch]) return
  desk.auto = { ...desk.auto, [batch]: 'looking' }
  const here = () => desk.imports.some((i) => i.batch === batch)
  let result: AutoState = 'none'
  brokeOff.delete(batch)
  try {
    const rows = list ?? (await api.editorImportSongs(batch)).songs
    const match = await autoMatch(rows)
    if (match && here()) {
      const inGrid = grid?.batch() === batch ? grid : null
      const waiting = { ...(inGrid ? inGrid.changes() : (desk.waiting[batch] ?? {})) }
      for (const c of match.changes) {
        const value = c.value.trim().replace(/\s+/g, ' ')
        const fields = { ...(waiting[c.song.id] ?? {}) }
        if (fields[c.field] !== undefined || value === fileValue(c.song, c.field)) continue
        fields[c.field] = value
        waiting[c.song.id] = fields
      }
      if (inGrid) inGrid.put(waiting)
      setWaiting(batch, waiting)
      desk.found = {
        ...desk.found,
        [batch]: { album: match.release.title, artist: match.release.artist, changed: Object.keys(waiting).length > 0 },
      }
      result = 'matched'
      // A cover only when the files have none.
      if (match.release.has_cover !== false && rows.every((s) => !s.art_hash)) {
        const res = await fetch(api.editorReleaseCover(match.hit.source, match.hit.id))
        if (res.ok) {
          const blob = await res.blob()
          const kind = blob.type === 'image/png' ? 'png' : 'jpg'
          const file = new File([blob], `cover.${kind}`, { type: blob.type })
          await unlocked(() => api.editorImportCover(rows.map((s) => s.id), file))
          if (grid?.batch() === batch) await grid.reload()
        }
      }
    }
  } catch {
    if (!desk.found[batch]) brokeOff.add(batch)
    result = desk.found[batch] ? 'matched' : 'none'
  }
  if (here()) desk.auto = { ...desk.auto, [batch]: result }
}

let lookingAll = false
/** Looks up every import not looked up yet, one after another. */
export async function lookUpAll() {
  if (lookingAll) return
  lookingAll = true
  try {
    for (;;) {
      const next = desk.imports.find((i) => !desk.auto[i.batch])
      if (!next) break
      await lookUp(next.batch)
    }
  } finally {
    lookingAll = false
  }
}
