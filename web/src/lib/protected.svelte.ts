// Protected Areas: actions that change the library need the admin to unlock
// them first (password, and a two-step code at the strictest level for admins
// who have two-step). A request the server refuses with 423 opens the unlock
// sheet, and carries on once it's open. The few most dangerous actions
// (making an admin, changing another admin's account, turning off someone's
// two-step, purging the audit trail) ask for the password again even when
// unlocked: the server refuses those with 428 and the sheet asks to confirm.
import { api, ApiError } from './api'

type Ask = { confirm: boolean; resolve: (opened: boolean) => void }

export const unlockAsk = $state<{ current: Ask | null }>({ current: null })

/** Opens the unlock sheet (or, with `confirm`, the confirm-again sheet); true
 * if the admin gave the password, false if they gave up. */
export function askToUnlock(confirm = false): Promise<boolean> {
  return new Promise((resolve) => {
    unlockAsk.current?.resolve(false)
    unlockAsk.current = { confirm, resolve }
  })
}

/** For a plain link to a protected download (a backup): asks to unlock first
 * unless the areas are already open, then follows it. */
export async function downloadUnlocked(href: string): Promise<void> {
  const status = await api.protectedStatus().catch(() => null)
  if (status && !status.open && !(await askToUnlock())) return
  location.href = href
}

/** Runs a protected request, asking to unlock (or to confirm with the
 * password again) when the server says so. */
export async function unlocked<T>(run: () => Promise<T>): Promise<T> {
  for (let asked = 0; ; asked++) {
    try {
      return await run()
    } catch (e) {
      const locked = e instanceof ApiError && e.status === 423
      const confirm = e instanceof ApiError && e.status === 428
      if (asked >= 2 || !(locked || confirm) || !(await askToUnlock(confirm))) throw e
    }
  }
}
