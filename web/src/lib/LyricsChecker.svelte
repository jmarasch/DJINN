<script lang="ts">
  // The Lyrics Checker in Library Problems: the listener hears songs whose
  // lyrics a person wrote and says which lyrics aren't the song's. Started
  // and paused here; it ends by itself once everything asked for is heard.
  import { onMount, type Snippet } from 'svelte'
  import { api } from './api'
  import { locale, t } from './i18n.svelte'
  import { toast } from './state.svelte'
  import type { LyricsVerify } from './types'

  /** `open` picks a fix report; what it says is drawn as `children`. */
  let { open, busy, children }: { open: () => void; busy: boolean; children: Snippet } = $props()

  let info = $state<LyricsVerify | null>(null)
  const n = (x: number) => x.toLocaleString(locale.code)

  async function load() {
    try {
      info = await api.lyricsVerify()
    } catch {
      // Shown next time.
    }
  }
  onMount(() => {
    void load()
    const timer = setInterval(() => void load(), 5000)
    return () => clearInterval(timer)
  })

  async function save(change: { on?: boolean; all?: boolean; part?: number }) {
    if (!info) return
    try {
      await api.setLyricsVerify({ on: info.on, all: info.all, ...change })
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
    await load()
  }

  const able = $derived(!!info?.ready && !info.needs_vocals)
  /** Songs still to hear in the scope chosen. */
  const left = $derived(info ? (info.all ? info.counts.waiting : info.counts.odd) : 0)
  const hours = $derived(info?.secs_per_song ? (left * info.secs_per_song) / 3600 : null)
  const heard = $derived(
    info ? info.counts.right + info.counts.wrong + info.counts.unsure + info.counts.no_singing + info.counts.failed : 0,
  )
</script>

<section class="card">
  <h3>{t('lvf.title')}</h3>
  <p class="small muted">{t('lvf.intro')}</p>
  {#if info}
    {#if !info.ready}
      <p class="small">{t('lvf.install_first')}</p>
    {:else if info.needs_vocals}
      <p class="small">{t('lvf.needs_vocals')}</p>
    {:else}
      <label>
        {t('lvf.which')}
        <select value={info.all ? 'all' : 'odd'} onchange={(e) => save({ all: e.currentTarget.value === 'all' })}>
          <option value="odd">{t('lvf.odd')}</option>
          <option value="all">{t('lvf.all')}</option>
        </select>
      </label>
      <label>
        {t('lvf.part')}
        <select value={info.part} onchange={(e) => save({ part: Number(e.currentTarget.value) })}>
          {#each [25, 33, 50, 100] as part (part)}
            <option value={part}>{t(`lvf.part_${part}`)}</option>
          {/each}
        </select>
      </label>
    {/if}
    {#if able || heard}
      <div class="progress">
        {#if heard}<progress max={heard + left} value={heard}></progress>{/if}
        <p class="small">
          {#if !left && !info.on}
            {t(heard ? 'lvf.all_done' : 'lvf.nothing')}
          {:else}
            {#if info.on}<span class="spinner" aria-hidden="true"></span>{:else if heard || info.now.length}<strong>{t('lvf.is_paused')}</strong>{/if}
            {t('lvf.left', { n: n(left) })}{hours !== null && left ? (hours < 1 ? t('lvf.under_hour') : t('lvf.about', { n: Math.round(hours) })) : '. '}
            {#if info.on && info.held}<strong>{t('lvf.paused')}</strong>
            {:else if info.on && info.now.length}{t('lvf.now', { song: info.now.map((s) => (s.artist ? `${s.artist} - ${s.title}` : s.title)).join(', ') })}{/if}
          {/if}
        </p>
      </div>
    {/if}
    {#if heard}
      <p class="small">
        {t('lvf.right', { n: n(info.counts.right) })},
        <strong>{t('lvf.wrong', { n: n(info.counts.wrong) })}</strong>,
        {t('lvf.unsure', { n: n(info.counts.unsure) })},
        {t('lvf.no_singing', { n: n(info.counts.no_singing) })}{#if info.counts.failed}, {t('lvf.failed', { n: n(info.counts.failed) })}{/if}
      </p>
    {/if}
    {#if heard && info.signs.length}
      <details>
        <summary class="small">{t('lvf.signs')}</summary>
        <table class="small">
          <thead>
            <tr><th>{t('lvf.sign')}</th><th>{t('lvf.checked')}</th><th>{t('lvf.were_wrong')}</th><th>{t('lvf.waiting')}</th><th>{t('lvf.chance')}</th></tr>
          </thead>
          <tbody>
            {#each info.signs as s (s.sign)}
              <tr><td>{t(`sign.${s.sign}`)}</td><td>{n(s.checked)}</td><td>{n(s.wrong)}</td><td>{n(s.waiting)}</td><td>{s.chance}%</td></tr>
            {/each}
          </tbody>
        </table>
      </details>
    {/if}
  {/if}
  <div class="actions">
    {#if able && info}
      <button class="primary" disabled={info.on || !left} onclick={() => save({ on: true })}>{t('lvf.start')}</button>
      <button disabled={!info.on} onclick={() => save({ on: false })}>{t('lvf.pause')}</button>
    {/if}
    {#if heard}<a class="button" href="/api/lyrics/verify/report.zip" download>{t('lvf.report')}</a>{/if}
    <button disabled={busy} onclick={open}>{t('lf.choose')}</button>
  </div>
  <p class="small muted">{t('lvf.report_note')}</p>
  {@render children()}
</section>

<style>
  progress {
    width: 100%;
  }

  summary {
    cursor: pointer;
  }

  td,
  th {
    padding: 3px 12px 3px 0;
    text-align: left;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
</style>
