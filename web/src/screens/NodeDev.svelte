<script lang="ts">
  // A node's Dev page: options only for testing, for its owner only (the
  // browser that set it up, the node's own screen, or whoever types the node
  // code shown there and on its console).
  import { onMount } from 'svelte'
  import { t } from '../lib/i18n.svelte'

  interface DevOptions {
    test_builds: boolean
    test_builds_in_config: boolean
  }

  let options = $state<DevOptions | null>(null)
  let locked = $state(false)
  let code = $state('')
  let error = $state('')
  let busy = $state(false)

  async function load() {
    error = ''
    const res = await fetch('/api/node/dev').catch(() => null)
    if (res?.status === 403) {
      locked = true
      return
    }
    if (!res?.ok) {
      error = t('common.failed')
      return
    }
    locked = false
    options = await res.json()
  }

  async function unlock(e: SubmitEvent) {
    e.preventDefault()
    busy = true
    error = ''
    try {
      const res = await fetch('/api/node/owner', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ code }),
      })
      if (!res.ok) throw new Error((await res.json().catch(() => null))?.error ?? t('common.failed'))
      code = ''
      await load()
    } catch (err) {
      error = err instanceof Error ? err.message : t('common.failed')
    } finally {
      busy = false
    }
  }

  async function setTestBuilds(on: boolean) {
    busy = true
    error = ''
    try {
      const res = await fetch('/api/node/dev', {
        method: 'PUT',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ test_builds: on }),
      })
      if (!res.ok) throw new Error((await res.json().catch(() => null))?.error ?? t('common.failed'))
      options = await res.json()
    } catch (err) {
      error = err instanceof Error ? err.message : t('common.failed')
    } finally {
      busy = false
    }
  }

  onMount(() => {
    document.title = 'DJINN node: Dev'
    void load()
  })
</script>

<main class="narrow">
  <div class="card">
    <h1>{t('ndv.title')}</h1>
    <p class="muted">{t('ndv.intro')}</p>
    {#if locked}
      <form class="unlock" onsubmit={unlock}>
        <p class="small muted">{t('ndv.locked')}</p>
        <label>
          {t('np2.owner_code')}
          <input bind:value={code} autocomplete="off" autocapitalize="off" spellcheck="false" maxlength="20" required />
        </label>
        <button class="primary" disabled={busy}>{t('np2.owner_enter')}</button>
      </form>
    {:else if options}
      <label class="switch">
        <input
          type="checkbox"
          checked={options.test_builds || options.test_builds_in_config}
          disabled={busy || options.test_builds_in_config}
          onchange={(e) => setTestBuilds(e.currentTarget.checked)}
        />
        {t('ndv.test_builds')}
      </label>
      <p class="small muted">
        {options.test_builds_in_config ? t('ndv.test_builds_config') : t('ndv.test_builds_note')}
      </p>
    {/if}
    {#if error}<p class="error">{error}</p>{/if}
    <p><a href="/node">{t('ndv.back')}</a></p>
  </div>
</main>

<style>
  main.narrow {
    max-width: 460px;
    margin: 0 auto;
    padding: 10vh 16px 32px;
  }

  .unlock {
    display: grid;
    gap: 0.6rem;
  }
</style>
