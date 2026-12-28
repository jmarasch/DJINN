<script lang="ts">
  // Library Problems, a song's lyrics: the words it has beside what the
  // lyrics listener heard, and the ways to put them right.
  import { onMount, type Snippet } from 'svelte'
  import { api } from './api'
  import { t } from './i18n.svelte'
  import { unlocked } from './protected.svelte'
  import { toast } from './state.svelte'
  import type { LyricsCheck, ProblemKind, ProblemSong } from './types'

  let {
    kind,
    song,
    onfixed,
    children,
  }: { kind: ProblemKind; song: ProblemSong; onfixed: (batch: number | null) => void; children: Snippet } = $props()

  let words = $state('')
  let had = $state('')
  let source = $state('')
  let check = $state<LyricsCheck | null>(null)
  let loaded = $state(false)
  let busy = $state(false)
  let toFile = $state(false)
  // An AI's own lyrics aren't checked: it would only agree with itself.
  // svelte-ignore state_referenced_locally
  const checkable = kind !== 'ai_lyrics' && kind !== 'no_lyrics'

  async function load() {
    const [found, result] = await Promise.all([
      api.trackLyrics(song.id).catch(() => null),
      checkable ? api.lyricsCheck(song.id).catch(() => null) : null,
    ])
    had = found?.plain ?? found?.lines?.map((l) => l.text).join('\n') ?? ''
    words = had
    source = found?.source ?? ''
    check = result
    loaded = true
  }
  onMount(load)

  async function act(run: () => Promise<number | null | undefined>) {
    if (busy) return
    busy = true
    try {
      const batch = await unlocked(run)
      if (batch !== undefined) onfixed(batch)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    } finally {
      busy = false
    }
  }

  /** Clears what listeners reported once the lyrics are dealt with. */
  async function settled(batch: number | null = null) {
    if (kind === 'reported_lyrics') await api.clearSongReports(song.id).catch(() => {})
    return batch
  }

  const save = () =>
    act(async () => {
      await api.editLyrics(song.id, words)
      return settled(toFile ? (await api.lyricsToFile(song.id)).batch : null)
    })
  const remove = () =>
    act(async () => {
      if (!confirm(t('prob.remove_lyrics_q', { title: song.title }))) return undefined
      await api.blockLyrics(song.id)
      return settled()
    })
  const findOthers = () =>
    act(async () => {
      // The words it has are refused from now on, so another source answers.
      if (had) await api.blockLyrics(song.id)
      const result = (await api.editorLyricsFind([song.id], false)).songs[0]?.result
      if (result && ['timed', 'words', 'instrumental'].includes(result)) return settled()
      toast(t(had ? 'pl.none_removed' : 'pl.none'))
      await load()
      return undefined
    })
  const generate = () =>
    act(async () => {
      if (had) await api.blockLyrics(song.id)
      const done = await api.editorLyricsGenerate([song.id], false)
      if (done.songs[0]?.error) throw new Error(done.songs[0].error)
      toast(done.ai_on ? t('pl.asked') : t('pl.asked_off'))
      return settled()
    })
  const noWords = () =>
    act(async () => {
      await api.setNoWords([song.id], true)
      return settled()
    })
  const clean = () =>
    act(async () => {
      await api.cleanLyrics([song.id])
      toast(t('prob.cleaning'))
      return null
    })
  const say = (said: 'right' | 'wrong') =>
    act(async () => {
      await api.reviewLyrics(song.id, said)
      if (said === 'right') return settled()
      toast(t('pl.marked_wrong'))
      await load()
      return undefined
    })
  const listenNow = () =>
    act(async () => {
      const { songs } = await api.checkLyrics([song.id])
      toast(songs ? t('pl.will_listen') : t('pl.cant_listen'))
      return undefined
    })
</script>

{#if loaded}
  <div class="sides">
    <label class="side">
      <span class="small">
        <strong>{t('pl.has')}</strong>
        {#if source}<span class="muted">{t(`pl.from_${source}`)}</span>{/if}
      </span>
      <textarea rows="12" bind:value={words} placeholder={t('pl.paste')} spellcheck="false"></textarea>
    </label>
    {#if check?.heard}
      <div class="side">
        <span class="small">
          <strong>{t('pl.heard')}</strong>
          <span class="muted">{t('pl.common', { pct: check.shared_pct ?? 0 })}{check.sure_pct !== null ? t('pl.sure', { pct: check.sure_pct }) : ''}</span>
        </span>
        <pre class="small">{check.heard}</pre>
      </div>
    {/if}
  </div>
  {#if check?.verdict === 'no_singing'}<p class="small muted">{t('pl.no_singing')}</p>{/if}
  <div class="actions">
    {@render children()}
    <button class="primary small-button" disabled={busy || words === had || !words.trim()} onclick={save}>{t('pl.save')}</button>
    {#if song.editable}
      <label class="small tick"><input type="checkbox" bind:checked={toFile} /> {t('pl.to_file')}</label>
    {/if}
  </div>
  <div class="actions">
    {#if had && checkable}
      <button class="small-button" disabled={busy} onclick={() => say('right')}>{t('pl.right')}</button>
      {#if check?.reviewed !== 'wrong'}
        <button class="small-button" disabled={busy} onclick={() => say('wrong')}>{t('pl.wrong')}</button>
      {/if}
      <button class="small-button" disabled={busy} onclick={listenNow}>{t('pl.listen')}</button>
    {/if}
    {#if kind === 'junk_lyrics'}
      <button class="small-button" disabled={busy || !song.editable} onclick={clean}>{t('pl.clean')}</button>
    {/if}
    <button class="small-button" disabled={busy} title={had ? t('pl.find_title') : undefined} onclick={findOthers}
      >{had ? t('pl.find_others') : t('pl.find')}</button
    >
    <button class="small-button" disabled={busy} title={had ? t('pl.find_title') : undefined} onclick={generate}>{t('pl.generate')}</button>
    <button class="small-button" disabled={busy} title={t('lyrics.no_words_title')} onclick={noWords}>{t('lyrics.no_words')}</button>
    {#if had}
      <button class="small-button danger" disabled={busy} onclick={remove}>{t('prob.remove_block')}</button>
    {/if}
  </div>
{:else}
  <p class="small muted">{t('common.loading')}</p>
{/if}

<style>
  .sides {
    display: flex;
    flex-wrap: wrap;
    width: 100%;
    gap: 12px;
  }

  .side {
    display: flex;
    flex: 1 1 280px;
    flex-direction: column;
    min-width: 0;
    gap: 4px;
  }

  textarea,
  pre {
    width: 100%;
    height: 260px;
    margin: 0;
    padding: 8px 10px;
    overflow: auto;
    font: inherit;
    font-size: 0.85rem;
    white-space: pre-wrap;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--surface);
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
