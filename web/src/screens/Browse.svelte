<script lang="ts">
  import { t } from '../lib/i18n.svelte'
  // The library by artist, album, song or genre. The party app's songs
  // queue at the party; DJINN GO passes its own `song` and `songTile`.
  import type { Snippet } from 'svelte'
  import LibraryProgress from '../lib/LibraryProgress.svelte'
  import { api } from '../lib/api'
  import { isAdmin } from '../lib/state.svelte'
  import Art from '../lib/Art.svelte'
  import GenreCloud from '../lib/GenreCloud.svelte'
  import GenreTags from '../lib/GenreTags.svelte'
  import Icon from '../lib/Icon.svelte'
  import InfiniteList from '../lib/InfiniteList.svelte'
  import Counts from '../lib/Counts.svelte'
  import LikeCount from '../lib/LikeCount.svelte'
  import JumpStrip from '../lib/JumpStrip.svelte'
  import { watchScroll } from '../lib/scrollWatch.svelte'
  import { jumpCache, onListCacheClear } from '../lib/listCache'
  import TrackRow from '../lib/TrackRow.svelte'
  import TrackTile from '../lib/TrackTile.svelte'
  import type { AlbumFilter, AlbumSort, ArtistSort, GenreMap, Jump, LyricsFilter, Track, TrackSort } from '../lib/types'

  let {
    song,
    songTile,
    like,
    progress = true,
    stuckBelow,
  }: {
    /** A song in the list view; the party's request row by default. */
    song?: Snippet<[Track]>
    /** A song in the grid view. */
    songTile?: Snippet<[Track]>
    /** A button beside each artist and album (DJINN GO's heart). */
    like?: Snippet<['artist' | 'album', number, string]>
    /** Show the library check's progress at the top. */
    progress?: boolean
    /** What's stuck to the top of the page already, for the options to return under. */
    stuckBelow?: HTMLElement
  } = $props()

  type Tab = 'artists' | 'albums' | 'songs' | 'genres'
  type View = 'list' | 'grid'
  type GenreView = 'tags' | 'cloud'
  const tabs: { id: Tab; label: string }[] = [
    { id: 'artists', label: 'library.artists' },
    { id: 'albums', label: 'library.albums' },
    { id: 'songs', label: 'library.songs' },
    { id: 'genres', label: 'library.genres' },
  ]

  // Tab and sort last for the session; the list/grid choice is kept on
  // this device.
  let tab = $state((sessionStorage.getItem('djinn-browse-tab') as Tab) || 'artists')
  let sort = $state((sessionStorage.getItem('djinn-browse-sort') as TrackSort) || 'title')
  let albumSort = $state((sessionStorage.getItem('djinn-browse-album-sort') as AlbumSort) || 'name')
  let albumFilter = $state<AlbumFilter>('all')
  let lyricsFilter = $state<LyricsFilter>((sessionStorage.getItem('djinn-browse-lyrics') as LyricsFilter) || 'all')
  $effect(() => sessionStorage.setItem('djinn-browse-lyrics', lyricsFilter))
  // Admins with linked servers can pick whose songs the list shows:
  // '' everyone's, 'here' this library's, else a linked server's id.
  let fromFilter = $state(sessionStorage.getItem('djinn-browse-from') || '')
  $effect(() => sessionStorage.setItem('djinn-browse-from', fromFilter))
  let linkedServers = $state<{ server_id: string; name: string }[]>([])
  $effect(() => {
    if (!isAdmin()) return
    api
      .links()
      .then((list) => {
        linkedServers = list.links.filter((l) => l.status === 'linked')
        if (fromFilter && fromFilter !== 'here' && !linkedServers.some((l) => l.server_id === fromFilter)) fromFilter = ''
      })
      .catch(() => {})
  })
  const shownFrom = $derived(linkedServers.length ? fromFilter : '')
  let artistSort = $state((sessionStorage.getItem('djinn-browse-artist-sort') as ArtistSort) || 'name')
  let view = $state<View>(readView())
  let genreView = $state<GenreView>(readStored('djinn-genre-view') === 'cloud' ? 'cloud' : 'tags')
  let genres = $state<GenreMap | null>(null)
  let genresFailed = $state(false)
  $effect(() => sessionStorage.setItem('djinn-browse-tab', tab))
  $effect(() => sessionStorage.setItem('djinn-browse-sort', sort))
  $effect(() => sessionStorage.setItem('djinn-browse-album-sort', albumSort))
  $effect(() => sessionStorage.setItem('djinn-browse-artist-sort', artistSort))
  $effect(() => store('djinn-browse-view', view))
  $effect(() => store('djinn-genre-view', genreView))

  // The jump strip for the list on show: where each letter or year starts.
  /** Until the search box has been measured. */
  const STUCK_PX = 72
  let list = $state<{ jumpTo: (offset: number) => Promise<void> }>()
  const scroll = watchScroll()
  /** Where the top of the page really starts: below whatever's stuck up there. */
  let stuckTop = $state(STUCK_PX)
  $effect(() => {
    const box = stuckBelow
    if (!box) return
    const measure = () => {
      stuckTop = (parseFloat(getComputedStyle(box).top) || 0) + box.offsetHeight
    }
    measure()
    const watching = new ResizeObserver(measure)
    watching.observe(box)
    addEventListener('resize', measure)
    return () => {
      watching.disconnect()
      removeEventListener('resize', measure)
    }
  })

  async function toTop() {
    scroll.quiet()
    await list?.jumpTo(0)
    scrollTo({ top: 0 })
  }
  let lists = $state<HTMLElement>()
  let jumps = $state<Jump[]>([])
  const jumpKey = $derived(
    tab === 'albums'
      ? `albums-${albumSort}-${albumFilter}`
      : tab === 'songs'
        ? `songs-${sort}-${lyricsFilter}-${shownFrom}`
        : tab === 'artists'
          ? `artists-${artistSort}`
          : tab,
  )
  const byYear = $derived(
    (tab === 'albums' && (albumSort === 'year' || albumSort === 'oldest')) ||
      (tab === 'songs' && (sort === 'year' || sort === 'oldest')),
  )
  const newestFirst = $derived((tab === 'albums' ? albumSort : sort) === 'year')
  let cacheVersion = $state(0)
  $effect(() =>
    onListCacheClear(() => {
      cacheVersion++
      genres = null
    }),
  )

  $effect(() => {
    const k = jumpKey
    void cacheVersion
    const cached = jumpCache.get(k)
    jumps = cached ?? []
    if (cached || tab === 'genres') return
    const loading =
      tab === 'artists' ? api.artistJumps(artistSort) : tab === 'albums' ? api.albumJumps(albumSort, albumFilter) : api.trackJumps(sort, lyricsFilter, shownFrom)
    loading
      .then((found) => {
        jumpCache.set(k, found)
        if (k === jumpKey) jumps = found
      })
      .catch(() => {
        // No strip; the list still scrolls.
      })
  })
  /** The jump strip had no room beside the list and sits over its edge. */
  let stripInside = $state(false)
  const indexed = $derived(tab !== 'genres' && jumps.length > 1)

  // The genres load the first time their tab opens.
  $effect(() => {
    if (tab !== 'genres' || genres) return
    api
      .genres()
      .then((map) => (genres = map))
      .catch(() => (genresFailed = true))
  })

  function readView(): View {
    const saved = readStored('djinn-browse-view')
    if (saved === 'grid' || saved === 'list') return saved
    // Photo tiles on a phone until the person picks a layout.
    return window.matchMedia('(max-width: 899px)').matches ? 'grid' : 'list'
  }

  function readStored(key: string): string | null {
    try {
      return localStorage.getItem(key)
    } catch {
      return null
    }
  }

  function store(key: string, value: string) {
    try {
      localStorage.setItem(key, value)
    } catch {
      // Storage unavailable (private mode); the choice just isn't kept.
    }
  }

  const grid = $derived(view === 'grid')
  /** "12 songs" in the reader's language: `kind` is a count key. */
  const plural = (n: number, kind: string) => t(`count.${kind}`, { n })
  const initial = (name: string) => name.charAt(0).toUpperCase()
</script>

{#if progress}<LibraryProgress />{/if}

<div
  class="controls"
  class:returning={scroll.up}
  style:top={scroll.up ? `${stuckTop}px` : null}
>
  <div class="bar">
    <div class="tabs" role="tablist">
      {#each tabs as item (item.id)}
        <button role="tab" aria-selected={tab === item.id} class:active={tab === item.id} onclick={() => (tab = item.id)}>
          {t(item.label)}
        </button>
      {/each}
    </div>
    <div class="views" role="group" aria-label={t('br.layout')}>
      {#if tab === 'genres'}
        <button
          class:active={genreView === 'tags'}
          aria-label={t('br.tags')}
          aria-pressed={genreView === 'tags'}
          onclick={() => (genreView = 'tags')}
        >
          <Icon name="list" size={20} />
        </button>
        <button
          class:active={genreView === 'cloud'}
          aria-label={t('br.cloud')}
          aria-pressed={genreView === 'cloud'}
          onclick={() => (genreView = 'cloud')}
        >
          <Icon name="cloud" size={20} />
        </button>
      {:else}
        <button class:active={!grid} aria-label={t('br.list')} aria-pressed={!grid} onclick={() => (view = 'list')}>
          <Icon name="list" size={20} />
        </button>
        <button class:active={grid} aria-label={t('br.grid')} aria-pressed={grid} onclick={() => (view = 'grid')}>
          <Icon name="grid" size={20} />
        </button>
      {/if}
    </div>
  </div>
  {#if tab === 'artists'}
    <label class="sort">
        <span class="muted small">{t('library.sort_by')}</span>
        <select bind:value={artistSort}>
          <option value="name">{t('library.sort_name')}</option>
          <option value="added">{t('library.sort_added')}</option>
        </select>
      </label>
  {:else if tab === 'albums'}
    <div class="album-filters">
        <label class="sort">
          <span class="muted small">{t('library.show')}</span>
          <select bind:value={albumFilter}>
            <option value="all">{t('library.all_albums')}</option>
            <option value="various">{t('library.various')}</option>
            <option value="soundtracks">{t('library.soundtracks')}</option>
          </select>
        </label>
        <label class="sort">
          <span class="muted small">{t('library.sort_by')}</span>
          <select bind:value={albumSort}>
            <option value="name">{t('library.sort_name')}</option>
            <option value="added">{t('library.sort_added')}</option>
            <option value="year">{t('library.sort_newest')}</option>
            <option value="oldest">{t('library.sort_oldest')}</option>
          </select>
        </label>
      </div>
  {:else if tab === 'songs'}
    <div class="album-filters">
      <label class="sort">
        <span class="muted small">{t('library.show')}</span>
        <select bind:value={lyricsFilter}>
          <option value="all">{t('library.all_songs')}</option>
          <option value="words">{t('library.with_lyrics')}</option>
          <option value="timed">{t('library.with_timed_lyrics')}</option>
        </select>
      </label>
      {#if linkedServers.length}
        <label class="sort">
          <span class="muted small">{t('library.from')}</span>
          <select bind:value={fromFilter}>
            <option value="">{t('library.from_everyone')}</option>
            <option value="here">{t('library.from_here')}</option>
            {#each linkedServers as server (server.server_id)}
              <option value={server.server_id}>{server.name}</option>
            {/each}
          </select>
        </label>
      {/if}
    <label class="sort">
        <span class="muted small">{t('library.sort_by')}</span>
        <select bind:value={sort}>
          <option value="title">{t('library.sort_title')}</option>
          <option value="artist">{t('library.sort_artist')}</option>
          <option value="added">{t('library.sort_added')}</option>
          <option value="popular">{t('library.sort_popular')}</option>
          <option value="year">{t('library.sort_newest')}</option>
          <option value="oldest">{t('library.sort_oldest')}</option>
        </select>
      </label>
    </div>
  {/if}
</div>

{#if indexed}
  <JumpStrip
    {jumps}
    years={byYear}
    {newestFirst}
    below={lists}
    minTop={stuckTop}
    bind:inside={stripInside}
    onjump={(offset) => {
      // Landing where it was asked to, not under the options.
      scroll.quiet()
      list?.jumpTo(offset)
    }}
  />
{/if}

{#if scroll.up && scroll.far}
  <button class="to-top" aria-label={t('common.back_to_top')} onclick={toTop}>
    <Icon name="up" size={24} />
  </button>
{/if}

<div class="lists" class:crowded={indexed && stripInside} bind:this={lists}>
  {#if tab === 'artists'}
        <InfiniteList
      bind:this={list}
      inset={stuckTop}
      cacheKey="artists-{artistSort}"
      load={(offset) => api.artists(artistSort, offset)}
      key={(a) => a.id}
      count={(n) => plural(n, 'artists')}
      {grid}
      empty={t('br.no_artists')}
    >
      {#snippet item(artist)}
        {#if grid}
          <div class="with-like">
            <a class="tile" href="#/artist/{artist.id}">
              <div class="cover"><Art hash={artist.art_hash} size={160} round={13} letter={initial(artist.name)} /></div>
              <span class="ellipsis center-text">{artist.name}</span>
              <span class="muted small center-text"
                >{plural(artist.track_count, 'songs')}<Counts plays={artist.plays} likes={artist.likes} /></span
              >
            </a>
            {#if like}<div class="tile-like">{@render like('artist', artist.id, artist.name)}</div>{/if}
          </div>
        {:else}
          <div class="row-with-like">
            <a class="row lead" href="#/artist/{artist.id}">
              <Art hash={artist.art_hash} size={44} round={999} letter={initial(artist.name)} />
              <span class="name">
                <span class="ellipsis block">{artist.name}</span>
                <span class="muted small ellipsis block narrow-only">
                  {plural(artist.track_count, 'songs')}<Counts plays={artist.plays} likes={artist.likes} />
                </span>
              </span>
              <span class="muted small counts wide-only">
                {#if artist.albums}{plural(artist.albums, 'albums')} · {/if}{plural(artist.track_count, 'songs')}{#if artist.plays}
                  · {plural(artist.plays, 'plays')}{/if}{#if like && artist.likes} · ♥ {artist.likes}{/if}
              </span>
            </a>
            {#if !like}<span class="wide-only"><LikeCount kind="artist" id={artist.id} name={artist.name} likes={artist.likes} /></span>{/if}
            <a class="row fill" href="#/artist/{artist.id}" tabindex="-1" aria-hidden="true">
              {#if artist.genres}
                <span class="genre-chips">
                  {#each artist.genres.split(',').slice(0, 3) as genre (genre)}
                    <span class="genre-chip">{genre.trim()}</span>
                  {/each}
                </span>
              {/if}
            </a>
            {#if like}<span>{@render like('artist', artist.id, artist.name)}</span>{/if}
          </div>
        {/if}
      {/snippet}
    </InfiniteList>
  {:else if tab === 'genres'}
    {#if genres === null}
      <p class="muted small">{genresFailed ? t('library.genres_failed') : t('library.genres_loading')}</p>
    {:else if genres.genres.length === 0}
      <p class="muted">
        No genres yet. They come from your songs' tags, MusicBrainz lookups (Admin > Rules), and AI listening (Admin >
        AI).
      </p>
    {:else}
      {#if genreView === 'cloud'}
        <GenreCloud />
      {:else}
        <p class="muted small">{plural(genres.genres.length, 'genres')}</p>
        <GenreTags map={genres} />
      {/if}
    {/if}
  {:else if tab === 'albums'}
        <InfiniteList
      bind:this={list}
      inset={stuckTop}
      cacheKey="albums-{albumSort}-{albumFilter}"
      load={(offset) => api.albums(albumSort, albumFilter, offset)}
      key={(a) => a.id}
      count={(n) => plural(n, 'albums')}
      {grid}
      empty={t('br.no_albums')}
    >
      {#snippet item(album)}
        {#if grid}
          <div class="with-like">
            <a class="tile" href="#/album/{album.id}">
              <div class="cover"><Art hash={album.art_hash} size={160} round={10} /></div>
              <span class="ellipsis">{album.title}</span>
              <span class="muted small ellipsis"
                >{album.artist}{byYear && album.year ? ` · ${album.year}` : ''}<Counts
                  plays={album.plays}
                  likes={album.likes}
                /></span
              >
            </a>
            {#if like}<div class="tile-like">{@render like('album', album.id, album.title)}</div>{/if}
          </div>
        {:else}
          <div class="row-with-like">
            <a class="row lead" href="#/album/{album.id}">
              <Art hash={album.art_hash} size={52} />
              <span class="name">
                <span class="ellipsis block">{album.title}</span>
                <span class="muted small ellipsis block">
                  {album.artist}{album.year ? ` · ${album.year}` : ''}<span class="narrow-only"
                    ><Counts plays={album.plays} likes={album.likes} /></span
                  >
                </span>
              </span>
              <span class="muted small counts wide-only">
                {#if album.songs}{plural(album.songs, 'songs')}{/if}{#if album.plays}
                  · {plural(album.plays, 'plays')}{/if}{#if like && album.likes} · ♥ {album.likes}{/if}
              </span>
            </a>
            {#if !like}<span class="wide-only"><LikeCount kind="album" id={album.id} name={album.title} likes={album.likes} /></span>{/if}
            <a class="row fill" href="#/album/{album.id}" tabindex="-1" aria-hidden="true">
              {#if album.genres}
                <span class="genre-chips">
                  {#each album.genres.split(',').slice(0, 3) as genre (genre)}
                    <span class="genre-chip">{genre.trim()}</span>
                  {/each}
                </span>
              {/if}
            </a>
            {#if like}<span>{@render like('album', album.id, album.title)}</span>{/if}
          </div>
        {/if}
      {/snippet}
    </InfiniteList>
  {:else}
        <InfiniteList
      bind:this={list}
      inset={stuckTop}
      cacheKey="songs-{sort}-{lyricsFilter}-{shownFrom}"
      load={(offset) => api.tracks(sort, offset, lyricsFilter, shownFrom)}
      key={(t) => t.id}
      count={(n) => plural(n, 'songs')}
      {grid}
    >
      {#snippet item(track)}
        {#if grid}
          {#if songTile}{@render songTile(track)}{:else}<TrackTile {track} />{/if}
        {:else if song}
          {@render song(track)}
        {:else}
          <TrackRow {track} note={byYear && track.year ? String(track.year) : null} rich />
        {/if}
      {/snippet}
    </InfiniteList>
  {/if}
</div>

<style>
  .bar {
    display: flex;
    gap: 8px;
    margin: 4px 0 8px;
  }

  .tabs,
  .views {
    display: flex;
    gap: 4px;
    padding: 4px;
    border: 1px solid var(--edge);
    border-radius: 14px;
    background: var(--surface);
  }

  .tabs {
    flex: 1;
    min-width: 0;
  }

  .tabs button,
  .views button {
    min-height: 40px;
    background: transparent;
    color: var(--muted);
  }

  .tabs button {
    flex: 1;
    min-width: 0;
    padding: 0 4px;
  }

  /* Four tabs and the layout buttons fit on a small phone. */
  @media (max-width: 400px) {
    .tabs button {
      font-size: 0.9375rem;
    }
  }

  .views button {
    width: 40px;
    padding: 0;
  }

  .tabs button.active,
  .views button.active {
    background: var(--accent);
    color: var(--accent-text);
    font-weight: 600;
    box-shadow: var(--glow-strong);
  }

  /* An artist's song and play counts stay on one line beside the name. */
  .counts {
    flex: none;
    white-space: nowrap;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 62px;
    color: var(--text);
    text-decoration: none;
    border-bottom: 1px solid var(--line);
  }

  .name {
    flex: 1;
    min-width: 0;
  }

  .row-with-like {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }

  .row-with-like .row {
    flex: 1;
    min-width: 0;
    border-bottom: none;
  }

  /* The second link only fills the rest of the row (it holds the genres). */
  .fill {
    display: none;
  }

  .with-like {
    position: relative;
    min-width: 0;
  }

  /* The heart sits on the cover's corner. */
  .tile-like {
    position: absolute;
    top: 4px;
    right: 4px;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.45);
  }

  .tile-like :global(button:not(.liked)) {
    color: #fff;
  }

  .block {
    display: block;
  }

  /* Details that only phones or only wide screens show. */
  .wide-only {
    display: none;
  }

  /* Genres sit beside an album or artist on wide screens only. */
  .genre-chips {
    display: none;
  }

  /* On wide screens each row is a neon card, like the concept's table. */
  @media (min-width: 900px) {
    .row-with-like {
      margin-bottom: 8px;
      padding: 0 12px 0 8px;
      border: 1px solid var(--edge);
      border-radius: 14px;
      background: var(--card-bg);
      box-shadow: var(--glow);
    }

    .row-with-like:hover {
      border-color: var(--edge-strong);
      box-shadow: var(--glow-strong);
    }

    .row {
      gap: 16px;
      padding: 6px 0;
    }

    /* The picture, name and counts stay together; the genres go to the far end. */
    .row-with-like .lead {
      flex: none;
    }

    .lead .name {
      flex: none;
      width: 260px;
    }

    .row-with-like .fill {
      display: flex;
      justify-content: flex-end;
    }

    .wide-only {
      display: inline;
    }

    .narrow-only {
      display: none;
    }

    .genre-chips {
      display: flex;
      flex: none;
      gap: 6px;
    }

    .genre-chip {
      padding: 4px 10px;
      border: 1px solid var(--edge);
      border-radius: 999px;
      background: var(--surface-2);
      color: var(--muted);
      font-size: 0.8125rem;
      white-space: nowrap;
    }
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    color: var(--text);
    text-decoration: none;
  }

  .center-text {
    text-align: center;
  }

  /* Square whatever the picture's shape: the list assumes every row is the
     same height. Without overflow hidden, a tall picture stretches the box
     past its aspect ratio. */
  .cover {
    aspect-ratio: 1;
    min-height: 0;
    overflow: hidden;
    border: 1px solid var(--edge);
    border-radius: 14px;
    box-shadow: var(--glow);
  }

  .cover :global(.art) {
    width: 100% !important;
    height: 100% !important;
  }

  /* Room for the jump strip on the right, when it's over the list rather
     than beside it. */
  .lists.crowded {
    padding-right: 18px;
  }

  /* In the page's flow, so the list doesn't move when they come back. */
  .controls {
    padding-bottom: 8px;
    background: var(--bg);
  }

  .controls.returning {
    position: sticky;
    z-index: 4;
    animation: slide-in 0.15s ease-out;
  }

  @keyframes slide-in {
    from {
      transform: translateY(-16px);
      opacity: 0;
    }
  }

  .to-top {
    position: fixed;
    right: 32px;
    bottom: calc(var(--clear-of-player, 0px) + 24px + env(safe-area-inset-bottom));
    z-index: 6;
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    padding: 0;
    border-radius: 999px;
    box-shadow: 0 2px 10px rgb(0 0 0 / 0.4);
  }

  .sort {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 10px;
    margin-bottom: 4px;
  }

  .album-filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    margin-bottom: 4px;
  }

  .album-filters .sort { margin-bottom: 0; }
</style>
