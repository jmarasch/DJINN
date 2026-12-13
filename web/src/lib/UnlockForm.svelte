<script lang="ts">
  // The password (and, at the strictest level, a two-step code for admins
  // who have two-step) that opens the protected areas, or confirms one
  // dangerous action again. In a sheet over Admin (UnlockSheet) or on the
  // library editor window's own lock screen.
  import { t } from './i18n.svelte'
  import { onMount } from 'svelte'
  import { api } from './api'
  import type { ProtectedStatus } from './types'

  let {
    onopened,
    note,
    skipIfOpen = true,
    confirm = false,
  }: {
    onopened: () => void
    /** What unlocking is for and when it locks again. */
    note: string
    /** Carries on at once if the areas are already open. */
    skipIfOpen?: boolean
    /** Confirms one dangerous action: asks even when already open. */
    confirm?: boolean
  } = $props()

  let status = $state<ProtectedStatus | null>(null)
  // A code only from admins who have two-step turned on.
  const needCode = $derived(status?.level === 'max' && status.two_step)
  let password = $state('')
  let code = $state('')
  let busy = $state(false)
  let error = $state('')

  onMount(() => {
    api
      .protectedStatus()
      .then((s) => {
        status = s
        if (skipIfOpen && !confirm && s.open) onopened()
      })
      .catch((e) => (error = e instanceof Error ? e.message : t('uf.load_failed')))
  })

  async function submit(e: SubmitEvent) {
    e.preventDefault()
    busy = true
    error = ''
    try {
      await (confirm ? api.protectedConfirm(password, code) : api.protectedEnter(password, code))
      onopened()
    } catch (err) {
      error = err instanceof Error ? err.message : t('common.failed')
      code = ''
    } finally {
      busy = false
    }
  }
</script>

<form onsubmit={submit}>
  <p class="small muted">
    {note}
    {#if confirm}
      {needCode ? t('uf.confirm_enter_code') : t('uf.confirm_enter')}
    {:else}
      {needCode ? t('uf.enter_code') : t('uf.enter')}
    {/if}
  </p>
  <label>
    {t('uf.password')}
    <input type="password" autocomplete="current-password" bind:value={password} />
  </label>
  {#if needCode}
    <label>
      {t('uf.code')}
      <input inputmode="numeric" autocomplete="one-time-code" placeholder={t('uf.code_hint')} bind:value={code} />
    </label>
  {/if}
  {#if error}<p class="small bad">{error}</p>{/if}
  <button class="primary" disabled={busy || !password}>{confirm ? t('uf.confirm') : t('ed.unlock')}</button>
</form>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  p {
    margin: 0;
  }

  .bad {
    color: var(--bad, #d33);
  }
</style>
