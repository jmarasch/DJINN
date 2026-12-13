<script lang="ts">
  // The Library Editor window's Library Problems tab: Clear and Rebuild
  // Genres (DJINN's genres, those set by hand kept, looked up again) and
  // Write Genres to Files (DJINN's genres into every song's file).
  import { onDestroy, onMount } from 'svelte'
  import { api } from './api'
  import { unlocked } from './protected.svelte'
  import { toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import type { GenreFiles, GenreSources } from './types'

  let info = $state<GenreSources | null>(null)
  let files = $state<GenreFiles | null>(null)
  let asking = $state<'rebuild' | 'write' | null>(null)
  let typed = $state('')
  let busy = $state(false)
  let timer: ReturnType<typeof setInterval> | undefined

  onMount(() => {
    void load()
    void loadFiles()
  })
  onDestroy(() => clearInterval(timer))

  async function load() {
    info = await api.genreSources().catch(() => null)
  }

  async function loadFiles() {
    files = await api.genreFiles().catch(() => null)
    clearInterval(timer)
    if (files?.running) timer = setInterval(async () => {
      files = await api.genreFiles().catch(() => files)
      if (!files?.running) {
        clearInterval(timer)
        void load()
      }
    }, 1500)
  }

  const word = $derived(asking === 'write' ? t('gwf.word') : t('gr.word'))
  const fmt = (n: number) => n.toLocaleString(locale.code)
  const ready = $derived(typed.trim().toUpperCase() === word.toUpperCase())

  function cancel() {
    asking = null
    typed = ''
  }

  async function go() {
    busy = true
    try {
      if (asking === 'rebuild') {
        await unlocked(() => api.rebuildGenres())
        toast(t('gr.done'))
        await load()
      } else {
        await unlocked(() => api.writeGenreFiles())
        toast(t('gwf.started'))
        await loadFiles()
      }
      cancel()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  const counts = (f: GenreFiles) => ({
    done: fmt(f.done),
    total: fmt(f.total),
    written: fmt(f.written),
    same: fmt(f.same),
    skipped: fmt(f.view_only),
    failed: fmt(f.failed),
  })
</script>

{#snippet confirm()}
  <form
    class="inline"
    onsubmit={(e) => {
      e.preventDefault()
      if (ready) void go()
    }}
  >
    <label>
      {t('gr.type', { word })}
      <input bind:value={typed} autocomplete="off" spellcheck="false" />
    </label>
    <button class="danger" disabled={busy || !ready}>
      {busy ? t('gr.working') : asking === 'write' ? t('gwf.confirm') : t('gr.confirm')}
    </button>
    <button type="button" disabled={busy} onclick={cancel}>{t('common.cancel')}</button>
  </form>
{/snippet}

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
  {#if asking === 'rebuild'}
    {@render confirm()}
  {:else}
    <button class="danger" disabled={asking !== null} onclick={() => (asking = 'rebuild')}>{t('gr.button')}</button>
  {/if}
</section>

<section class="card">
  <h3>{t('gwf.title')}</h3>
  <p class="small muted">{t('gwf.note')}</p>
  {#if files?.running}
    <p class="small"><span class="spinner" aria-hidden="true"></span> {t('gwf.progress', counts(files))}</p>
    {#if files.total}<progress max={files.total} value={files.done}></progress>{/if}
    <button onclick={() => api.stopGenreFiles().then(loadFiles)}>{t('gwf.stop')}</button>
  {:else}
    {#if files?.finished_at}
      <p class="small">{t('gwf.done', counts(files))}</p>
    {/if}
    {#if asking === 'write'}
      {@render confirm()}
    {:else}
      <button class="danger" disabled={asking !== null} onclick={() => (asking = 'write')}>{t('gwf.button')}</button>
    {/if}
  {/if}
</section>

<style>
  progress {
    width: 100%;
  }
</style>
