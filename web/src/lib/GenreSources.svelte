<script lang="ts">
  // Admin > Library: where album info comes from. Albums are asked of the
  // sources in the order listed until one has them (for genres, one with a
  // genre in the list), each can be switched off, and Discogs needs a token.
  import { onDestroy, onMount } from 'svelte'
  import { api } from './api'
  import SecretInput from './SecretInput.svelte'
  import { toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import type { GenreSource, GenreSources } from './types'

  let info = $state<GenreSources | null>(null)
  let token = $state('')
  let busy = $state(false)
  let timer: ReturnType<typeof setInterval> | undefined

  const names: Record<GenreSource, string> = {
    discogs: 'Discogs',
    deezer: 'Deezer',
    apple: 'Apple',
    musicbrainz: 'MusicBrainz',
    spotify: 'Spotify',
  }

  async function load() {
    info = await api.genreSources().catch(() => null)
  }

  onMount(() => {
    void load()
    // Progress while the lookups run.
    timer = setInterval(() => {
      if (info?.running) void load()
    }, 3000)
  })
  onDestroy(() => clearInterval(timer))

  async function saveOrder(list: GenreSources['sources']) {
    busy = true
    try {
      await api.saveGenreSources({ sources: list.map((s) => ({ source: s.source, on: s.on })) })
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  function move(i: number, by: number) {
    if (!info) return
    const list = [...info.sources]
    const j = i + by
    if (j < 0 || j >= list.length) return
    ;[list[i], list[j]] = [list[j], list[i]]
    void saveOrder(list)
  }

  function toggle(i: number) {
    if (!info) return
    const list = info.sources.map((s, k) => (k === i ? { ...s, on: !s.on } : s))
    void saveOrder(list)
  }

  async function saveToken(remove = false) {
    busy = true
    try {
      await api.saveGenreSources({ discogs_token: remove ? '' : token.trim() })
      token = ''
      toast(remove ? t('gsrc.token_removed') : t('gsrc.token_saved'))
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  async function lookNow() {
    await api.genreLookupNow().catch(() => {})
    toast(t('gsrc.started'))
    setTimeout(() => void load(), 1000)
  }

  const fmt = (n: number) => n.toLocaleString(locale.code)
</script>

<section class="card" data-advanced>
  <h3>{t('gsrc.title')}</h3>
  <p class="small muted">{t('gsrc.note')}</p>
  {#if info}
    {#if !info.lookups_on}
      <p class="small warn">{t('gsrc.lookups_off')}</p>
    {/if}
    <ol class="sources">
      {#each info.sources as s, i (s.source)}
        <li class:off={!s.on}>
          <label class="check">
            <input type="checkbox" checked={s.on} disabled={busy} onchange={() => toggle(i)} />
            <span>{names[s.source]}</span>
          </label>
          {#if s.on && s.missing}<span class="small muted">{t(`gsrc.missing_${s.source}`)}</span>{/if}
          <span class="moves">
            <button type="button" class="icon" disabled={busy || i === 0} aria-label={t('gsrc.up', { name: names[s.source] })} onclick={() => move(i, -1)}>&uarr;</button>
            <button type="button" class="icon" disabled={busy || i === info.sources.length - 1} aria-label={t('gsrc.down', { name: names[s.source] })} onclick={() => move(i, 1)}>&darr;</button>
          </span>
        </li>
      {/each}
    </ol>

    <form
      class="inline"
      onsubmit={(e) => {
        e.preventDefault()
        void saveToken()
      }}
    >
      <label>
        {t('gsrc.token')}
        <SecretInput
          bind:value={token}
          label={t('gsrc.token')}
          placeholder={info.has_discogs_token ? t('libx.secret_saved') : t('gsrc.token_hint')}
        />
      </label>
      <button disabled={busy || !token.trim()}>{t('common.save')}</button>
      {#if info.has_discogs_token}<button type="button" disabled={busy} onclick={() => saveToken(true)}>{t('common.remove')}</button>{/if}
    </form>
    <p class="small muted">
      {t('gsrc.token_how')}
      <a href="https://www.discogs.com/settings/developers" target="_blank" rel="noopener noreferrer">discogs.com/settings/developers</a>
    </p>

    {#if info.running && info.progress.source}
      <p class="small">
        {t('gsrc.running', {
          source: names[info.progress.source],
          done: fmt(info.progress.done),
          total: fmt(info.progress.total),
          found: fmt(info.progress.found),
        })}
      </p>
    {:else}
      {#if info.last}
        <p class="small muted">{t('gsrc.last', { asked: fmt(info.last.asked), found: fmt(info.last.found) })}</p>
        {#each info.last.unavailable as [source, why] (source)}
          <p class="small muted">{names[source]}: {why}</p>
        {/each}
      {/if}
      <button type="button" disabled={!info.lookups_on} onclick={lookNow}>{t('gsrc.look_now')}</button>
    {/if}

    {#if info.unknown.length}
      <details>
        <summary class="small">{t('gsrc.unknown', { n: info.unknown.length })}</summary>
        <p class="small muted">{t('gsrc.unknown_note')}</p>
        <p class="small">
          {#each info.unknown as [word, n], i (word)}{i ? ', ' : ''}{word} ({fmt(n)}){/each}
        </p>
      </details>
    {/if}
  {/if}
</section>

<style>
  .sources {
    list-style: none;
    padding: 0;
    margin: 0.5rem 0 1rem;
    display: grid;
    gap: 0.35rem;
    max-width: 32rem;
  }
  .sources li {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.35rem 0.6rem;
    border: 1px solid var(--edge);
    border-radius: 8px;
  }
  .sources li.off span:not(.moves) {
    opacity: 0.55;
  }
  .moves {
    margin-left: auto;
    display: flex;
    gap: 0.25rem;
  }
  .sources .check {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 0.5rem;
    margin: 0;
  }
  .sources .check input {
    width: auto;
    margin: 0;
  }
  .warn {
    color: var(--warn, #e0a030);
  }
</style>
