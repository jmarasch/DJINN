<script lang="ts">
  import { t } from '../../lib/i18n.svelte'
  // The whole library: search as you type, or browse by artist, album,
  // song or genre (the same browser as the party app). Tapping a song in
  // the big lists plays it, then songs like it. Descriptions ("chill house",
  // "upbeat like KREAM") also list the songs that fit, read by the AI reader
  // when the phrase reader doesn't know every word.
  import { api } from '../../lib/api'
  import Art from '../../lib/Art.svelte'
  import ScrollRow from '../../lib/ScrollRow.svelte'
  import type { SearchResults, Track } from '../../lib/types'
  import Browse from '../../screens/Browse.svelte'
  import { isBlocked, playList, playRadio, tapSong } from '../player.svelte'
  import Icon from '../../lib/Icon.svelte'
  import SongList from '../SongList.svelte'
  import SongRow from '../SongRow.svelte'
  import LikeButton from '../LikeButton.svelte'
  import SongTile from '../SongTile.svelte'
  import NotInLibrary from '../../lib/NotInLibrary.svelte'
  import { toast } from '../../lib/state.svelte'
  import { playlistName } from '../../lib/format'
  import SearchMode from '../../lib/SearchMode.svelte'
  import LyricQuote from '../../lib/LyricQuote.svelte'
  import { LyricSearch, rememberedMode, rememberMode } from '../../lib/lyricSearch.svelte'
  import { askDelay, SearchEntry } from '../../lib/searchWait.svelte'

  let searchBar = $state<HTMLElement>()

  let query = $state(remembered())
  let results = $state<SearchResults | null>(null)
  let error = $state('')
  /** The AI reader is reading the query. */
  let thinking = $state(false)
  let latest = 0

  function remembered(): string {
    try {
      return sessionStorage.getItem('go-search') ?? ''
    } catch {
      return ''
    }
  }

  /** What has waited long enough (or had Enter) to be searched. */
  const entry = new SearchEntry(remembered())
  $effect(() => entry.typed(query))

  /** Everything, or only songs' words. */
  let mode = $state(rememberedMode('go-search-mode'))
  const lyricSearch = new LyricSearch()

  $effect(() => {
    rememberMode('go-search-mode', mode)
    if (mode !== 'lyrics') return
    lyricSearch.find(entry.ready)
  })

  $effect(() => {
    try {
      sessionStorage.setItem('go-search', query)
    } catch {
      // Private browsing: the search just isn't remembered.
    }
  })

  $effect(() => {
    const q = entry.ready
    if (!q || mode === 'lyrics') {
      results = null
      return
    }
    const id = ++latest
    thinking = false
    void (async () => {
      try {
        const found = await api.search(q)
        if (id !== latest) return
        results = found
        error = ''
        if (!found.ask) return
        // Words the phrase reader didn't know: let the AI reader have a go
        // (a few seconds).
        thinking = true
        const extra = askDelay()
        if (extra) await new Promise((resolve) => setTimeout(resolve, extra))
        if (id !== latest) return
        const read = await api.ask(q)
        if (id === latest && read && results) results = { ...results, described: read }
      } catch (e) {
        if (id === latest && !results) error = e instanceof Error ? e.message : t('gsr.failed')
      } finally {
        if (id === latest) thinking = false
      }
    })()
  })

  const described = $derived(results?.described ?? null)
  /** Matches by name come first when there are any; a description with
   * nothing by that name leads with what fits. */
  const describedFirst = $derived(!!described && !results?.tracks.length && !results?.artists.length)

  /** Keeps a search's songs as one of your playlists. */
  async function savePlaylist(search: string, tracks: Track[]) {
    try {
      const list = await api.goCreatePlaylist(playlistName(search), tracks.map((t) => t.id))
      toast(t('search.made_playlist', { name: list.name }))
      location.hash = `/playlist/${list.id}`
    } catch (e) {
      toast(e instanceof Error ? e.message : t('search.playlist_failed'), true)
    }
  }

  /** A tap in the big lists: the song, then songs like it (or into the
   * queue, if that's what taps do). */
  const play = (track: Track) => tapSong(track, () => playRadio(track))
</script>

{#snippet describedSection()}
  {#if thinking}
    <p class="small muted thinking"><span class="spinner" aria-hidden="true"></span> {t('go.thinking')}</p>
  {/if}
  {#if described}
    <div class="described-head">
      <h2>
        {t('search.matches')} <span class="muted">{described.summary.join(' · ')}</span>
        {#if described.read_by_ai}<span class="tag">{t('search.read_by_ai')}</span>{/if}
      </h2>
      {#if described.tracks.length}
        <p class="small muted">
          {t('search.fit', { n: described.total })}{described.total > described.tracks.length
            ? t('search.showing', { n: described.tracks.length })
            : ''}.{described.unknown.length ? ` ${t('search.not_sure', { words: described.unknown.join(' ') })}` : ''}
        </p>
        <div class="actions">
          <button onclick={() => playList(described.tracks)}>{t('go.play_all')}</button>
          <button onclick={() => described && savePlaylist(described.summary.join(' '), described.tracks)}>{t('search.save_playlist')}</button>
        </div>
      {:else}
        <p class="small muted">{t('search.nothing_fits')}</p>
      {/if}
    </div>
    {#if described.artists.length}
      <div class="chips">
        {#each described.artists as artist (artist.id)}
          <a class="chip" href="#/artist/{artist.id}">{artist.name}</a>
        {/each}
      </div>
    {/if}
    <SongList tracks={described.tracks} />
  {/if}
{/snippet}

<div class="search-bar" bind:this={searchBar}>
  <input
    class="search"
    type="search"
    placeholder={mode === 'lyrics' ? t('search.lyrics_placeholder') : t('search.placeholder')}
    bind:value={query}
    aria-label={t('gsr.search')}
    autocomplete="off"
    autocapitalize="none"
    enterkeyhint="search"
    onkeydown={(e) => {
      if (e.key === 'Enter') entry.now(query)
    }}
  />
  <SearchMode bind:mode />
</div>
{#if entry.waiting(query)}
  <button class="link press-enter" onclick={() => entry.now(query)}>{t('search.press_enter')}</button>
{/if}
{#if error}<p class="error">{error}</p>{/if}

{#if mode === 'lyrics'}
  {#if !query.trim()}
    <p class="muted small">{t('search.lyrics_hint')}</p>
  {:else if lyricSearch.hits.length}
    <h2>{t('search.lyric_matches')}</h2>
    <div class="actions">
      <button onclick={() => playList(lyricSearch.hits.map((h) => h.track))}>{t('go.play_all')}</button>
    </div>
    {#each lyricSearch.hits as hit, i (hit.track.id)}
      <SongRow
        track={hit.track}
        onplay={() => tapSong(hit.track, () => playList(lyricSearch.hits.map((h) => h.track), i))}
      />
      <LyricQuote line={hit.line} query={lyricSearch.query} how={hit.how} />
    {/each}
    {#if lyricSearch.more}
      <button class="more" disabled={lyricSearch.loading} onclick={() => lyricSearch.showMore()}>{t('search.show_more')}</button>
    {/if}
  {:else if lyricSearch.error}
    <p class="error">{lyricSearch.error}</p>
  {:else if !lyricSearch.loading && entry.ready && lyricSearch.query === entry.ready}
    <p class="muted">{t('search.no_lyric_matches', { query: entry.ready })}</p>
  {/if}
{:else if !query.trim()}
  <Browse progress={false} stuckBelow={searchBar}>
    {#snippet song(track)}
      <SongRow {track} onplay={() => play(track)} />
    {/snippet}
    {#snippet songTile(track)}
      <SongTile {track} onplay={() => play(track)} />
    {/snippet}
    {#snippet like(kind, id, name)}
      <LikeButton {kind} {id} {name} />
    {/snippet}
  </Browse>
{:else if results}
  {#if describedFirst}{@render describedSection()}{/if}
  {#if results.artists.length}
    <h2>{t('library.artists')}</h2>
    <ScrollRow gap={12}>
      {#each results.artists as artist (artist.id)}
        <div class="tile-wrap">
          <a class="tile" href="#/artist/{artist.id}">
            <Art hash={artist.art_hash} size={88} round={999} letter={artist.name[0]} />
            <span class="small">{#if isBlocked('artist', artist.id)}<span class="never" title={t('gb.never_mark')}><Icon name="heart-off" size={14} /></span>{/if}{artist.name}</span>
          </a>
          <div class="corner"><LikeButton kind="artist" id={artist.id} name={artist.name} size={18} /></div>
        </div>
      {/each}
    </ScrollRow>
  {/if}
  {#if results.albums.length}
    <h2>{t('library.albums')}</h2>
    <ScrollRow gap={12}>
      {#each results.albums as album (album.id)}
        <div class="tile-wrap">
          <a class="tile" href="#/album/{album.id}">
            <Art hash={album.art_hash} size={88} />
            <span class="small">{#if isBlocked('album', album.id)}<span class="never" title={t('gb.never_mark')}><Icon name="heart-off" size={14} /></span>{/if}{album.title}</span>
            <span class="muted small">{album.artist}</span>
          </a>
          <div class="corner"><LikeButton kind="album" id={album.id} name={album.title} size={18} /></div>
        </div>
      {/each}
    </ScrollRow>
  {/if}
  {#if results.tracks.length}
    <h2>{t('library.songs')}</h2>
    <div class="actions">
      <button onclick={() => results && playList(results.tracks)}>{t('go.play_all')}</button>
      <button onclick={() => results && savePlaylist(entry.ready, results.tracks)}>{t('search.save_playlist')}</button>
    </div>
    <SongList tracks={results.tracks} />
  {:else if !described?.tracks.length && !results.lyrics?.length && !thinking}
    <h2>{t('library.songs')}</h2>
    <p class="muted">{t('go.no_songs')}</p>
  {/if}
  {#if results.lyrics?.length}
    <h2>{t('search.lyric_matches')}</h2>
    {#each results.lyrics as hit (hit.track.id)}
      <SongRow
        track={hit.track}
        onplay={() => tapSong(hit.track, () => playList(results?.lyrics?.map((h) => h.track) ?? [hit.track], results?.lyrics?.indexOf(hit) ?? 0))}
      />
      <LyricQuote line={hit.line} query={entry.ready} how={hit.how} />
    {/each}
    <button class="link" onclick={() => (mode = 'lyrics')}>{t('search.more_in_lyrics')}</button>
  {/if}
  {#if !describedFirst}{@render describedSection()}{/if}
  <NotInLibrary {query} />
{/if}

<style>
  .never {
    display: inline-flex;
    vertical-align: -2px;
    margin-right: 4px;
  }

  .more {
    display: block;
    margin: 12px auto;
  }

  .link {
    padding: 0;
    background: none;
    color: var(--accent);
    font-size: 0.875rem;
  }

  .search-bar {
    position: sticky;
    top: calc(var(--nav-height, 0px) + 8px);
    z-index: 5;
    padding: 0 0 10px;
  }

  /* A neon box, level with the back button on wide screens. */
  .search {
    width: 100%;
    min-height: 48px;
    padding: 0 16px;
    border: 1px solid var(--edge);
    border-radius: 16px;
    background: var(--surface-2);
    box-shadow: var(--glow);
    font-size: 1.0625rem;
  }

  .search:focus-visible {
    border-color: var(--edge-strong);
    box-shadow: var(--glow-strong);
  }

  @media (min-width: 900px) {
    .search-bar {
      top: 8px;
    }
  }

  h2 {
    margin: 18px 0 8px;
    font-size: 1.05rem;
  }

  .thinking {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 12px 0;
  }

  .tag {
    margin-left: 6px;
    padding: 1px 6px;
    border: 1px solid var(--line);
    border-radius: 999px;
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--muted);
    vertical-align: 2px;
  }

  .described-head h2 {
    margin-bottom: 2px;
  }

  .described-head p {
    margin: 0 0 8px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 8px;
  }

  .chips {
    margin-bottom: 8px;
  }

  .tile {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 4px;
    width: 88px;
    color: inherit;
    text-decoration: none;
  }

  .tile-wrap {
    position: relative;
    flex: none;
  }

  /* The heart sits on the picture's corner. */
  .corner {
    position: absolute;
    top: 0;
    right: 0;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.45);
  }

  .corner :global(button:not(.liked)) {
    color: #fff;
  }

  .tile span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
