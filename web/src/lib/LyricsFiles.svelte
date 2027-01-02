<script lang="ts">
  // The Library Editor window's Library Problems tab: the Lyrics Checker with
  // an opened fix report under its buttons (its wrong lyrics come out of the
  // files and the database), and Lyrics in Tags (tags and .lrc files made to
  // agree).
  // Both look first and say what they'd change.
  import { onDestroy, onMount } from 'svelte'
  import { api } from './api'
  import { locale, t } from './i18n.svelte'
  import LyricsChecker from './LyricsChecker.svelte'
  import { unlocked } from './protected.svelte'
  import { toast } from './state.svelte'
  import type { LyricsFiles, LyricsTagsWhat } from './types'

  let info = $state<LyricsFiles | null>(null)
  let busy = $state(false)
  /** Songs unticked in the report's list. */
  let left = $state<number[]>([])
  let all = $state(false)
  let picker = $state<HTMLInputElement>()

  let what = $state<LyricsTagsWhat>('match')
  let keep = $state(true)
  let rightOnly = $state(false)
  let folder = $state('')
  /** What the last look was for: changing a choice asks for a new one. */
  let looked = $state('')

  let timer: ReturnType<typeof setInterval> | undefined
  const n = (x: number) => x.toLocaleString(locale.code)
  const SHOWN = 50

  async function load() {
    info = await api.lyricsFiles().catch(() => info)
    clearInterval(timer)
    if (info?.running) timer = setInterval(load, 1500)
  }
  onMount(load)
  onDestroy(() => clearInterval(timer))

  async function act(work: () => Promise<unknown>) {
    busy = true
    try {
      await work()
      await load()
      return true
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
      return false
    } finally {
      busy = false
    }
  }

  async function choose(e: Event & { currentTarget: HTMLInputElement }) {
    const file = e.currentTarget.files?.[0]
    e.currentTarget.value = ''
    if (!file) return
    left = []
    all = false
    await act(() => api.loadLyricsReport(file))
  }

  const apply = () => act(() => unlocked(() => api.applyLyricsReport(left)))
  const choices = $derived(JSON.stringify([what, keep, rightOnly, folder.trim()]))

  async function tags(preview: boolean) {
    const ask = { what, preview, keep, right_only: rightOnly, folder: folder.trim() }
    const now = choices
    if (await act(() => unlocked(() => api.lyricsTags(ask)))) looked = preview ? now : ''
  }

  const onReport = $derived(info?.what === 'report')
  const onTags = $derived(!!info?.what && info.what !== 'report')
  const ready = $derived(onTags && !!info?.preview && !info.running && !info.stopped && !info.error && looked === choices)
  const writes = $derived(info ? info.tags_out + info.tags_in + info.lrc_saved : 0)
  const rows = $derived(all ? (info?.rows ?? []) : (info?.rows ?? []).slice(0, SHOWN))

  /** The counts worth saying, in order. */
  const lines = $derived(
    info
      ? (
          [
            ['tags_in', info.tags_in],
            ['tags_out', info.tags_out],
            ['lrc_saved', info.lrc_saved],
            ['lrc_out', info.lrc_out],
            ['database', info.database],
            ['same', info.same],
            ['left_wrong', info.left_wrong],
            ['left_unchecked', info.left_unchecked],
            ['view_only', info.view_only],
            ['failed', info.failed],
          ] as [string, number][]
        ).filter(([, count]) => count > 0)
      : [],
  )
</script>

{#snippet progress()}
  {#if info}
    <p class="small"><span class="spinner" aria-hidden="true"></span> {t(info.preview ? 'lf.looking' : 'lf.working', { done: n(info.done), total: n(info.total) })}</p>
    {#if info.total}<progress max={info.total} value={info.done}></progress>{/if}
    <button class="small-button" onclick={() => act(() => api.stopLyricsFiles())}>{t('lf.stop')}</button>
  {/if}
{/snippet}

{#snippet counts()}
  <ul class="small">
    {#each lines as [name, count] (name)}<li>{t(`lf.c_${name}`, { n: n(count) })}</li>{/each}
  </ul>
{/snippet}

{#snippet outcome()}
  {#if info?.error}
    <p class="small error">{info.error}</p>
  {:else if info?.stopped}
    <p class="small">{t('lf.stopped')}</p>
  {/if}
  {#if info && !info.preview && info.finished_at}
    <p class="small"><strong>{t('lf.done')}</strong> {info.batch ? t('lf.undo') : ''}</p>
    {@render counts()}
  {/if}
{/snippet}

<input bind:this={picker} type="file" accept=".zip,.json,application/zip,application/json" hidden onchange={choose} />
<LyricsChecker open={() => picker?.click()} busy={busy || !!info?.running}>
  {#if info?.running && onReport}
    {@render progress()}
  {:else}
    {#if onReport}{@render outcome()}{/if}
    {#if onReport && info?.preview && info.report && !info.stopped && !info.error}
      {@const r = info.report}
      <p class="small">{t('lf.found', { wrong: n(r.wrong), right: n(r.right), date: new Date(r.made_at).toLocaleDateString(locale.code) })}</p>
      <ul class="small">
        {#if r.changed}<li>{t('lf.changed', { n: n(r.changed) })}</li>{/if}
        {#if r.not_here}<li>{t('lf.not_here', { n: n(r.not_here) })}</li>{/if}
      </ul>
      {#if info.rows.length}
        <p class="small"><strong>{t('lf.would')}</strong></p>
        {@render counts()}
        <ul class="songs">
          {#each rows as row (row.track_id)}
            <li>
              <label>
                <input
                  type="checkbox"
                  checked={!left.includes(row.track_id)}
                  onchange={(e) => (left = e.currentTarget.checked ? left.filter((x) => x !== row.track_id) : [...left, row.track_id])}
                />
                <span class="grow">
                  <strong>{row.artist ? `${row.artist} - ${row.title}` : row.title}</strong>
                  <span class="small muted words">{row.start}</span>
                  <span class="small muted">
                    {[row.tag && t('lf.in_tag'), row.lrc && t('lf.in_lrc'), row.database && t('lf.in_db'), row.view_only && t('lf.in_view_only')].filter(Boolean).join(', ')}
                  </span>
                </span>
              </label>
            </li>
          {/each}
        </ul>
        {#if info.rows.length > SHOWN && !all}
          <button class="small-button" onclick={() => (all = true)}>{t('lf.show_all', { n: n(info.rows.length) })}</button>
        {/if}
      {:else}
        <p class="small"><strong>{t('lf.nothing')}</strong></p>
      {/if}
      <div class="actions">
        <button class:danger={info.rows.length > 0} disabled={busy} onclick={apply}>
          {info.rows.length ? t('lf.apply') : t('lf.apply_right')}
        </button>
        <button disabled={busy} onclick={() => act(() => api.dropLyricsReport())}>{t('common.cancel')}</button>
      </div>
    {/if}
  {/if}
</LyricsChecker>

<section class="card">
  <h3>{t('lf.tags')}</h3>
  <p class="small muted">{t('lf.tags_note')}</p>
  {#if info?.running && onTags}
    {@render progress()}
  {:else}
    <fieldset>
      {#each ['match', 'strip', 'fill'] as const as choice (choice)}
        <label>
          <input type="radio" bind:group={what} value={choice} />
          <span><strong>{t(`lf.w_${choice}`)}</strong><br /><span class="small muted">{t(`lf.w_${choice}_note`)}</span></span>
        </label>
      {/each}
    </fieldset>
    {#if what !== 'fill'}
      <label class="tick"><input type="checkbox" bind:checked={keep} /> {t('lf.keep')}</label>
    {/if}
    {#if what !== 'strip'}
      <label class="tick"><input type="checkbox" bind:checked={rightOnly} /> {t('lf.right_only')}</label>
    {/if}
    <label>
      {t('lf.folder')}
      <input bind:value={folder} placeholder={t('lf.folder_hint')} spellcheck="false" />
    </label>
    {#if onTags}{@render outcome()}{/if}
    {#if ready}
      <p class="small"><strong>{writes ? t('lf.would') : t('lf.nothing')}</strong></p>
      {@render counts()}
    {/if}
    <div class="actions">
      {#if ready && writes}
        <button class="danger" disabled={busy || info?.running} onclick={() => tags(false)}>{t('lf.go')}</button>
      {/if}
      <button disabled={busy || info?.running} onclick={() => tags(true)}>{t(ready ? 'lf.look_again' : 'lf.look')}</button>
    </div>
  {/if}
</section>

<style>
  progress {
    width: 100%;
  }

  ul {
    margin: 0;
    padding-left: 1.2em;
  }

  .songs {
    max-height: 420px;
    overflow: auto;
    padding: 0;
    list-style: none;
  }

  .songs label,
  fieldset label,
  .tick {
    display: flex;
    flex-direction: row;
    align-items: flex-start;
    gap: 10px;
  }

  .tick {
    align-items: center;
  }

  .songs li {
    padding: 8px 0;
    border-top: 1px solid var(--edge);
  }

  .songs .grow {
    min-width: 0;
  }

  .songs .grow > span {
    display: block;
    overflow-wrap: anywhere;
  }

  fieldset {
    display: grid;
    gap: 10px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
