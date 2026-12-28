<script lang="ts">
  import { locale, t } from './i18n.svelte'
  import { onMount } from 'svelte'
  import { api } from './api'
  import { toast } from './state.svelte'
  import type { CopySettings } from './types'

  let form = $state<CopySettings | null>(null)
  let genres = $state('')
  let kept = $state(0)
  let free = $state<number | null>(null)
  let examples = $state<{ title: string; path: string }[]>([])
  let saving = $state(false)

  function size(bytes: number): string {
    const one = (n: number) => n.toLocaleString(locale.code, { maximumFractionDigits: 1 })
    return bytes >= 1e12 ? `${one(bytes / 1e12)} TB` : bytes >= 1e9 ? `${one(bytes / 1e9)} GB` : `${one(bytes / 1e6)} MB`
  }

  async function load() {
    try {
      const answer = await api.linkCopies()
      form = { folder: answer.folder, max_gb: answer.max_gb, patterns: answer.patterns }
      genres = answer.patterns.genres.join(', ')
      kept = answer.kept_bytes
      free = answer.free
    } catch {
      form = null
    }
  }
  onMount(load)

  function current(): CopySettings | null {
    if (!form) return null
    return {
      ...form,
      max_gb: Math.max(0, Math.round(Number(form.max_gb) || 0)),
      patterns: {
        ...form.patterns,
        genres: genres
          .split(',')
          .map((g) => g.trim())
          .filter(Boolean),
      },
    }
  }

  // The examples follow the patterns as they're typed.
  let timer: ReturnType<typeof setTimeout> | undefined
  $effect(() => {
    const settings = current()
    if (!settings) return
    clearTimeout(timer)
    timer = setTimeout(async () => {
      try {
        examples = await api.previewLinkCopies(settings.patterns)
      } catch {
        examples = []
      }
    }, 300)
  })

  async function save(e: SubmitEvent) {
    e.preventDefault()
    const settings = current()
    if (!settings) return
    saving = true
    try {
      await api.saveLinkCopies(settings)
      toast(t('common.saved'))
      await load()
    } catch (err) {
      toast(err instanceof Error ? err.message : t('common.save_failed_short'), true)
    } finally {
      saving = false
    }
  }
</script>

<section class="card wide">
  <h3>{t('lk.copies_title')}</h3>
  <p class="small muted">{t('lk.copies_intro')}</p>
  {#if form}
    <form class="stack" onsubmit={save}>
      <label>
        {t('lk.copies_folder')}
        <input bind:value={form.folder} placeholder="/srv/music-pool" autocomplete="off" />
      </label>
      <p class="small muted">
        {t('lk.copies_folder_note')}
        {#if form.folder && kept > 0}{t('lk.copies_kept', { size: size(kept) })}{/if}
        {#if free !== null}{t('lk.keep_free', { size: size(free) })}{/if}
      </p>
      <label>
        {t('lk.copies_limit')}
        <input type="number" min="0" step="1" bind:value={form.max_gb} />
      </label>
      <p class="small muted">{t('lk.copies_limit_note')}</p>

      <h4>{t('lk.patterns')}</h4>
      <p class="small muted">{t('lk.patterns_note')}</p>
      <label>
        {t('lk.pattern_regular')}
        <input bind:value={form.patterns.regular} autocomplete="off" />
      </label>
      <label>
        {t('lk.pattern_various')}
        <input bind:value={form.patterns.various} autocomplete="off" />
      </label>
      <label>
        {t('lk.pattern_soundtracks')}
        <input bind:value={form.patterns.soundtracks} autocomplete="off" />
      </label>
      <label>
        {t('lk.pattern_genres')}
        <input bind:value={genres} placeholder="Classical, Opera" autocomplete="off" />
      </label>
      <label>
        {t('lk.pattern_genre')}
        <input bind:value={form.patterns.genre_pattern} autocomplete="off" />
      </label>
      <label>
        {t('lk.number_letter')}
        <input bind:value={form.patterns.number_letter} autocomplete="off" />
      </label>
      {#if examples.length}
        <div class="examples">
          <b class="small">{t('lk.examples')}</b>
          {#each examples as example, i (i)}
            <code>{example.path}</code>
          {/each}
        </div>
      {/if}
      <div class="buttons">
        <button class="primary" disabled={saving}>{t('common.save')}</button>
      </div>
    </form>
  {/if}
</section>

<style>
  form {
    gap: 12px;
  }
  h4 {
    margin: 12px 0 0;
  }
  p {
    margin: -6px 0 0;
  }
  .examples {
    display: grid;
    gap: 4px;
  }
  .examples code {
    font-size: 0.85em;
    word-break: break-all;
  }
</style>
