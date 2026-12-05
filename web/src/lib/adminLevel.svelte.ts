// How much of Admin is shown: Basic (everyday settings) or Advanced
// (everything), in Admin > System. Each admin's own choice, kept on the
// server; Basic until they choose Advanced. Only what's
// shown changes: a hidden setting keeps working. Marked in the pages with
// `data-advanced` (hidden on Basic) and in the menu by `advanced` sections.

import { api } from './api'

export type AdminLevel = 'basic' | 'advanced'

export const adminLevel = $state<{ level: AdminLevel; loaded: boolean }>({ level: 'basic', loaded: false })

export async function loadAdminLevel() {
  try {
    adminLevel.level = (await api.adminLevel()).level
  } catch {
    // Everything stays reachable through Find a setting.
  }
  adminLevel.loaded = true
}

export async function setAdminLevel(level: AdminLevel) {
  if (adminLevel.level === level) return
  adminLevel.level = level
  try {
    await api.setAdminLevel(level)
  } catch {
    // Shown for this visit even if it couldn't be saved.
  }
}
