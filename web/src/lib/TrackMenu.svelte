<script lang="ts">
  // A song's extra actions, behind a "more" button.
  import AddToPlaylist from './AddToPlaylist.svelte'
  import { api } from './api'
  import GenreChips from './GenreChips.svelte'
  import LyricsSheet from './LyricsSheet.svelte'
  import ReportSong from './ReportSong.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'
  import TagEditor from './TagEditor.svelte'
  import { t } from './i18n.svelte'
  import { hasPlaylists, isAdmin, toast } from './state.svelte'
  import type { TagField, Track, TrackEdit, TrackTags } from './types'

  let { track }: { track: Track } = $props()
  let menu = $state(false)
  let playlist = $state(false)
  let reporting = $state(false)
  let viewing = $state(false)
  let tags = $state<TrackTags | null>(null)
  let editing = $state<TrackEdit | null>(null)
  // The "Sounds like" genre just taken off, for Undo while the menu is open.
  let removed = $state<string | null>(null)

  async function editTags() {
    menu = false
    try {
      editing = await api.trackEdit(track.id)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('tm.open_failed'), true)
    }
  }

  const songFields: TagField[] = ['title', 'artist', 'album', 'album_artist', 'year', 'genre']

  // The song's genres and styles, once the menu opens.
  $effect(() => {
    if (!menu || tags) return
    api
      .trackTags(track.id)
      .then((t) => (tags = t))
      .catch(() => {})
  })

  $effect(() => {
    if (!menu) removed = null
  })

  async function removeStyle(genre: string) {
    try {
      await api.removeStyle(track.id, genre)
      if (tags) tags.styles = tags.styles.filter((s) => s !== genre)
      removed = genre
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.remove_failed'), true)
    }
  }

  async function undoRemove() {
    const genre = removed
    if (!genre) return
    try {
      await api.restoreStyle(track.id, genre)
      if (tags) tags.styles = [...tags.styles, genre]
      removed = null
    } catch (e) {
      toast(e instanceof Error ? e.message : t('tm.put_back_failed'), true)
    }
  }

  function similar() {
    menu = false
    location.hash = `/similar/${track.id}`
  }

  // Takes the song's lyrics away as bad and blocks that source's same text.
  // When an AI made or timed them, the song keeps a red microphone and the AI
  // leaves it alone until its lyrics are allowed again.
  async function removeLyrics() {
    menu = false
    if (!confirm(t('tm.remove_lyrics_q', { title: track.title }))) return
    try {
      await api.blockLyrics(track.id, 'removed from the song menu')
      if (track.lyrics_ai) track.lyrics_failed = 1
      track.lyrics = 0
      track.lyrics_ai = 0
      toast(t('lyrics.removed'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('lyrics.remove_failed'), true)
    }
  }

  async function setNoWords(on: boolean) {
    menu = false
    try {
      await api.setNoWords([track.id], on)
      track.instrumental = on ? 1 : 0
      toast(on ? t('lyrics.no_words_marked') : t('lyrics.has_words_done'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  async function radio() {
    menu = false
    try {
      await api.playRadio({ kind: 'track', id: track.id })
      toast(t('tm.radio', { title: track.title }))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('radio.failed'), true)
    }
  }
</script>

<button class="icon-only" aria-label={t('tm.more_for', { title: track.title })} onclick={() => (menu = true)}>
  <Icon name="more" size={20} />
</button>
{#if menu}
  <Sheet title={track.title} onclose={() => (menu = false)}>
    {#if tags && (tags.genres.length || tags.styles.length || removed)}
      <div class="tags">
        {#if tags.genres.length}
          <span class="small muted">{t('tm.genres')}</span>
          <GenreChips genres={tags.genres} onopen={() => (menu = false)} />
        {/if}
        {#if tags.styles.length || removed}
          <span class="small muted">{t('tm.sounds_like')}</span>
          <div class="styles">
            <GenreChips
              genres={tags.styles}
              onopen={() => (menu = false)}
              onremove={isAdmin() ? removeStyle : undefined}
            />
            {#if removed}
              <p class="small muted">
                {t('tm.took_off', { genre: removed })} <button class="link" onclick={undoRemove}>{t('rq.undo')}</button>
              </p>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
    {#if track.lyrics}
      <button
        class="item"
        onclick={() => {
          menu = false
          viewing = true
        }}><Icon name="lyrics" /> {t('menu.view_lyrics')}</button
      >
    {/if}
    <button class="item" onclick={similar}><Icon name="similar" /> {t('menu.more_like_this')}</button>
    {#if hasPlaylists()}
      <button
        class="item"
        onclick={() => {
          menu = false
          playlist = true
        }}><Icon name="playlist" /> {t('menu.add_to_playlist')}</button
      >
    {/if}
    {#if isAdmin()}
      <button class="item" onclick={radio}><Icon name="radio" /> {t('menu.start_radio_song')}</button>
      <button class="item" onclick={editTags}><Icon name="edit" /> {t('menu.edit_tags')}</button>
      {#if track.lyrics}
        <button class="item" onclick={removeLyrics}><Icon name="lyrics-outline" /> {t('menu.remove_lyrics')}</button>
      {:else}
        <button class="item" title={t('lyrics.no_words_title')} onclick={() => setNoWords(!track.instrumental)}
          ><Icon name="lyrics-outline" /> {track.instrumental ? t('lyrics.has_words') : t('lyrics.no_words')}</button
        >
      {/if}
    {/if}
    <button
      class="item"
      onclick={() => {
        menu = false
        reporting = true
      }}><Icon name="warning" /> {t('menu.report')}</button
    >
  </Sheet>
{/if}
{#if reporting}
  <ReportSong song={track} onclose={() => (reporting = false)} />
{/if}
{#if viewing}
  <LyricsSheet song={track} onclose={() => (viewing = false)} />
{/if}
{#if editing}
  {@const song = editing.track}
  <TagEditor
    title={t('tm.edit_tags')}
    trackIds={[song.id]}
    fields={songFields}
    initial={{
      title: song.title,
      artist: song.artist ?? '',
      album: song.album ?? '',
      album_artist: song.album_artist ?? '',
      year: song.year?.toString() ?? '',
      genre: song.genre ?? tags?.genres.join(', ') ?? '',
    }}
    edited={songFields.filter((f) => editing?.edited[f] != null)}
    onclose={() => (editing = null)}
    onsaved={() => (editing = null)}
  />
{/if}
<AddToPlaylist kind="track" refId={track.id} label={track.title} trigger={false} bind:open={playlist} />

<style>
  .tags {
    display: grid;
    grid-template-columns: max-content 1fr;
    align-items: center;
    gap: 8px 12px;
    padding: 4px 4px 12px;
    border-bottom: 1px solid var(--line);
  }

  .styles {
    display: grid;
    gap: 6px;
  }

  .styles p {
    margin: 0;
  }

  .link {
    padding: 0;
    min-height: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font-size: 0.8125rem;
  }

  .item {
    width: 100%;
    justify-content: flex-start;
    gap: 12px;
    min-height: 52px;
    padding: 0 4px;
    border-radius: 0;
    border-bottom: 1px solid var(--line);
    background: transparent;
  }
</style>
