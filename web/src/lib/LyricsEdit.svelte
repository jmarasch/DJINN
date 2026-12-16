<script lang="ts">
  // The Library Editor's hand editing of a song's lyrics. Type or paste the
  // words; paste [mm:ss] lines to keep them timed. Saved in DJINN's database
  // (a re-scan or lookup never overwrites it); a button also writes them into
  // the song file.
  import { t } from './i18n.svelte'
  import { api } from './api'
  import type { Lyrics } from './types'
  import Sheet from './Sheet.svelte'
  import { toast } from './state.svelte'
  import { unlocked } from './protected.svelte'

  let {
    song,
    onsaved,
    onclose,
  }: {
    song: { id: number; title: string }
    /** After a save, so the grid can refresh the song's lyrics mark. */
    onsaved: () => void
    onclose: () => void
  } = $props()

  let text = $state('')
  /** The text as it was opened. */
  let before = ''
  let loading = $state(true)
  let busy = $state('')

  function two(n: number): string {
    return n.toString().padStart(2, '0')
  }

  function stamp(ms: number): string {
    const cs = Math.round(ms / 10)
    return `[${two(Math.floor(cs / 6000))}:${two(Math.floor((cs % 6000) / 100))}.${two(cs % 100)}]`
  }

  function toText(l: Lyrics | null): string {
    if (!l) return ''
    if (l.lines && l.lines.length) return l.lines.map((ln) => `${stamp(ln.ms)}${ln.text}`).join('\n')
    return l.plain ?? ''
  }

  $effect(() => {
    let live = true
    api
      .trackLyrics(song.id)
      .then((l) => live && ((text = before = toText(l)), (loading = false)))
      .catch(() => live && (loading = false))
    return () => {
      live = false
    }
  })

  async function save(): Promise<boolean> {
    busy = t('ed.lyr_saving')
    try {
      await unlocked(() => api.editLyrics(song.id, text))
      onsaved()
      return true
    } catch (e) {
      toast(e instanceof Error ? e.message : t('ed.lyr_save_failed'), true)
      return false
    } finally {
      busy = ''
    }
  }

  async function saveAndClose() {
    // Nothing typed: what the song has (a no-words mark too) stays.
    if (text === before) return onclose()
    if (await save()) {
      toast(t('ed.lyr_saved'))
      onclose()
    }
  }

  async function writeToFile() {
    // Save first, so the file gets exactly what is in the box.
    if (!(await save())) return
    busy = t('ed.lyr_writing')
    try {
      await unlocked(() => api.lyricsToFile(song.id))
      toast(t('ed.lyr_written'))
      onclose()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('ed.lyr_write_failed'), true)
    } finally {
      busy = ''
    }
  }
</script>

<Sheet title={t('ed.lyr_edit_title', { title: song.title })} {onclose} above>
  {#if loading}
    <p class="small muted">{t('common.loading')}</p>
  {:else}
    <p class="small muted">{t('ed.lyr_edit_hint')}</p>
    <textarea bind:value={text} rows="16" spellcheck="false" aria-label={t('ed.lyr_edit_title', { title: song.title })}
    ></textarea>
    <div class="row">
      <button class="small-button" disabled={!!busy} onclick={saveAndClose}>{t('ed.lyr_save')}</button>
      <button class="small-button" disabled={!!busy} onclick={writeToFile} title={t('ed.lyr_to_file_title')}>
        {t('ed.lyr_to_file')}
      </button>
      {#if busy}<span class="small muted">{busy}</span>{/if}
      <span class="grow"></span>
      <button class="link small" onclick={onclose}>{t('common.cancel')}</button>
    </div>
  {/if}
</Sheet>

<style>
  textarea {
    width: 100%;
    font-family: var(--mono, monospace);
    font-size: 0.9rem;
    line-height: 1.4;
    resize: vertical;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
  }

  .grow {
    flex: 1;
  }
</style>
