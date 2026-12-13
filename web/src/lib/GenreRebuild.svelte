<script lang="ts">
  // The Library Editor window's Library Problems tab: Clear and rebuild genres. Takes every genre
  // DJINN keeps away (the files keep theirs) and asks the genre sources
  // again, in the order set in Admin > Library.
  import { onMount } from 'svelte'
  import { api } from './api'
  import { unlocked } from './protected.svelte'
  import { toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import type { GenreSources } from './types'

  let info = $state<GenreSources | null>(null)
  let asking = $state(false)
  let typed = $state('')
  let busy = $state(false)

  onMount(() => {
    void load()
  })

  async function load() {
    info = await api.genreSources().catch(() => null)
  }

  const word = $derived(t('gr.word'))
  const fmt = (n: number) => n.toLocaleString(locale.code)

  async function rebuild() {
    busy = true
    try {
      const done = await unlocked(() => api.rebuildGenres())
      toast(t('gr.done', { n: done.corrections }))
      asking = false
      typed = ''
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }
</script>

<section class="card">
  <h3>{t('gr.title')}</h3>
  <p class="small muted">{t('gr.note')}</p>
  {#if info}
    <p class="small">
      {t('gr.counts', {
        songs: fmt(info.counts.songs),
        albums: fmt(info.counts.albums),
        artists: fmt(info.counts.artists),
        corrections: fmt(info.counts.corrections),
      })}
    </p>
  {/if}
  {#if !asking}
    <button class="danger" onclick={() => (asking = true)}>{t('gr.button')}</button>
  {:else}
    <form
      class="inline"
      onsubmit={(e) => {
        e.preventDefault()
        if (typed.trim().toUpperCase() === word.toUpperCase()) void rebuild()
      }}
    >
      <label>
        {t('gr.type', { word })}
        <input bind:value={typed} autocomplete="off" spellcheck="false" />
      </label>
      <button class="danger" disabled={busy || typed.trim().toUpperCase() !== word.toUpperCase()}>
        {busy ? t('gr.working') : t('gr.confirm')}
      </button>
      <button type="button" disabled={busy} onclick={() => ((asking = false), (typed = ''))}>{t('common.cancel')}</button>
    </form>
  {/if}
</section>
