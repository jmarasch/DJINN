<script lang="ts">
  // Admin > AI > Lyrics: the listener hears songs whose lyrics a person
  // wrote and says which lyrics aren't the song's.
  import { onMount } from 'svelte'
  import { api } from './api'
  import { openProblems } from './editorJump.svelte'
  import { locale, t } from './i18n.svelte'
  import { toast } from './state.svelte'
  import type { LyricsVerify } from './types'

  let info = $state<LyricsVerify | null>(null)
  let withOdd = $state(false)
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

  async function save(on: boolean, all: boolean) {
    try {
      await api.setLyricsVerify({ on, all })
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
    await load()
  }

  /** Songs still to hear in the scope chosen. */
  const left = $derived(info ? (info.all ? info.counts.waiting : info.counts.odd) : 0)
  const hours = $derived(info?.secs_per_song ? (left * info.secs_per_song) / 3600 : null)
  const heard = $derived(info ? info.counts.right + info.counts.wrong + info.counts.unsure + info.counts.no_singing : 0)
</script>

{#if info}
  <section class="card">
    <h3>{t('lvf.title')}</h3>
    <p class="small muted">{t('lvf.intro')}</p>
    <label class="switch">
      <input type="checkbox" checked={info.on} disabled={!info.ready && !info.on} onchange={(e) => save(e.currentTarget.checked, info?.all ?? false)} />
      {t('lvf.on')}
    </label>
    {#if !info.ready}<p class="small muted">{t('lvf.install_first')}</p>{/if}
    <label>
      {t('lvf.which')}
      <select value={info.all ? 'all' : 'odd'} onchange={(e) => save(info?.on ?? false, e.currentTarget.value === 'all')}>
        <option value="odd">{t('lvf.odd')}</option>
        <option value="all">{t('lvf.all')}</option>
      </select>
    </label>
    <p class="small">
      {#if info.on}
        {t('lvf.left', { n: n(left) })}{hours !== null && left ? (hours < 1 ? t('lvf.under_hour') : t('lvf.about', { n: Math.round(hours) })) : ''}
        {#if info.held}<strong>{t('lvf.paused')}</strong>
        {:else if info.now.length}{t('lvf.now', { song: info.now.map((s) => (s.artist ? `${s.artist} - ${s.title}` : s.title)).join(', ') })}{/if}
      {/if}
    </p>
    {#if heard || info.counts.failed}
      <ul class="small">
        <li>{t('lvf.right', { n: n(info.counts.right) })}</li>
        <li><strong>{t('lvf.wrong', { n: n(info.counts.wrong) })}</strong></li>
        <li>{t('lvf.unsure', { n: n(info.counts.unsure) })}</li>
        <li>{t('lvf.no_singing', { n: n(info.counts.no_singing) })}</li>
        {#if info.counts.failed}<li>{t('lvf.failed', { n: n(info.counts.failed) })}</li>{/if}
      </ul>
    {/if}
    {#if info.signs.length}
      <details>
        <summary class="small">{t('lvf.signs')}</summary>
        <p class="small muted">{t('lvf.signs_note')}</p>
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
    <div class="actions">
      <button class="small-button" onclick={openProblems}>{t('lvf.open')}</button>
      <a class="button small-button" href="/api/lyrics/verify/report.zip?odd={withOdd}" download>{t('lvf.report')}</a>
      <label class="small tick"><input type="checkbox" bind:checked={withOdd} /> {t('lvf.report_odd')}</label>
    </div>
    <p class="small muted">{t('lvf.report_note')}</p>
  </section>
{/if}

<style>
  ul {
    margin: 0;
    padding-left: 1.2em;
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

  .tick {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }
</style>
