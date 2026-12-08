// The house's visualizer settings (Admin > Visualizers), one copy shared by
// its two tabs so a change in one shows in the other.
import { api } from './api'
import { t } from './i18n.svelte'
import { toast } from './state.svelte'
import type { Visuals } from './visuals'

export const houseVisuals = $state<{ value: Visuals | null; failed: boolean }>({ value: null, failed: false })

let loading: Promise<void> | null = null

/** Fetches the settings once per page. */
export function loadHouseVisuals(): Promise<void> {
  loading ??= api.visuals().then(
    (value) => {
      houseVisuals.value = value
      houseVisuals.failed = false
    },
    () => {
      houseVisuals.failed = true
      loading = null
    },
  )
  return loading
}

/** Saves a change, shown at once and put back if the server refuses it. */
export async function saveHouseVisuals(next: Visuals) {
  const before = houseVisuals.value
  houseVisuals.value = next
  try {
    houseVisuals.value = await api.setVisuals(next)
  } catch (e) {
    houseVisuals.value = before
    toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
  }
}

/** Bumped when the installed MilkDrop presets change, so both tabs list
 * them again. */
export const milkInstalls = $state({ changed: 0 })

/** What an install or removal did (`milkdrop.rs` `InstallReport`). */
export interface InstallReport {
  changed: string[]
  already: string[]
  installed: string[]
}

/** Installs added presets (offered on the Visualizers tab) or takes them
 * off; taking off also takes them out of the rotation, so the settings are
 * fetched again. */
export async function installMilk(names: string[], install: boolean): Promise<InstallReport | null> {
  try {
    const res = await fetch('/api/visuals/milkdrop-installed', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ names, install }),
    })
    const data = await res.json().catch(() => null)
    if (!res.ok) throw new Error(data?.error ?? t('api.failed', { status: res.status }))
    milkInstalls.changed++
    if (!install) await reloadHouseVisuals()
    return data as InstallReport
  } catch (e) {
    toast(e instanceof Error ? e.message : String(e), true)
    return null
  }
}

/** Fetches the settings again (after the server changed them). */
export async function reloadHouseVisuals() {
  loading = null
  await loadHouseVisuals()
}
