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
