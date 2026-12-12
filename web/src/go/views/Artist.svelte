<script lang="ts">
  import { locale, t } from '../../lib/i18n.svelte'
  import { api } from '../../lib/api'
  import Art from '../../lib/Art.svelte'
  import ScrollRow from '../../lib/ScrollRow.svelte'
  import Icon from '../../lib/Icon.svelte'
  import type { ArtistDetail, ArtistSummary, Track } from '../../lib/types'
  import { toast } from '../../lib/state.svelte'
  import { likes, playList, startRadio, toggleLike } from '../player.svelte'
  import SongList from '../SongList.svelte'
  import LikeButton from '../LikeButton.svelte'
  import BlockButton from '../BlockButton.svelte'
  import SortChoice from '../../lib/SortChoice.svelte'
  import { albumOrders, releaseYear, sortAlbums, type AlbumSort } from '../../lib/albumSort'

  let { id }: { id: number } = $props()
  let artist = $state<ArtistDetail | null>(null)
  let similar = $state<ArtistSummary[]>([])
  let error = $state('')

  // The top songs here; Show all opens every song on a page of its own.
  let songTotal = $state(0)

  $effect(() => {
    songTotal = 0
    api
      .artistSongs(id, 0, 1)
      .then((page) => (songTotal = page.total))
      .catch(() => {})
  })

  /** Plays every song by the artist, shown or not. */
  async function playAll() {
    try {
      const page = await api.artistSongs(id, 0, 5000)
      if (page.tracks.length) playList(page.tracks)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('gar.play_failed'), true)
    }
  }

  $effect(() => {
    artist = null
    similar = []
    api
      .artist(id)
      .then((a) => (artist = a))
      .catch((e) => (error = e.message))
    api
      .similarArtists(id)
      .then((list) => (similar = list))
      .catch(() => {})
  })

  const songs = $derived(artist ? artist.top_tracks : [])
  let albumSort = $state<AlbumSort>('release')
</script>

{#if error}<p class="error">{error}</p>{/if}
{#if artist}
  <header>
    <Art hash={artist.art_hash} size={120} round={999} letter={artist.name[0]} />
    <h1>{artist.name}</h1>
  </header>
  <div class="buttons">
    <button class="primary" onclick={playAll} disabled={!songTotal}><Icon name="play" /> {t('go.play_all')}</button>
    {#if songs[0]}<button onclick={() => startRadio(songs[0])}><Icon name="radio" /> {t('go.radio')}</button>{/if}
    <button
      class="icon"
      class:liked={likes.artist.has(artist.id)}
      aria-pressed={likes.artist.has(artist.id)}
      aria-label={t('gar.like_artist')}
      onclick={() => artist && toggleLike('artist', artist.id)}
    >
      <Icon name={likes.artist.has(artist.id) ? 'heart' : 'heart-outline'} />
    </button>
    <BlockButton kind="artist" ref={artist.id} name={artist.name} />
  </div>
  {#if songs.length}
    <h2>{t('library.songs')}{#if songTotal}<span class="muted small">{` (${songTotal.toLocaleString(locale.code)})`}</span>{/if}</h2>
    <SongList tracks={songs} />
    {#if songs.length < songTotal}
      <a class="more button" href="#/artist/{artist.id}/songs">{t('go.show_all_songs', { n: songTotal })}</a>
    {/if}
  {/if}
  {#if artist.albums.length}
    <div class="section-head">
      <h2>{t('library.albums')}</h2>
      {#if artist.albums.length > 1}
        <SortChoice options={albumOrders()} bind:value={albumSort} storageKey="djinn-go-artist-album-sort" label={t('av.sort_albums')} />
      {/if}
    </div>
    <ScrollRow gap={12}>
      {#each sortAlbums(artist.albums, albumSort) as album (album.id)}
        <div class="tile-wrap">
          <a class="tile" href="#/album/{album.id}">
            <Art hash={album.art_hash} size={120} />
            <span class="small">{album.title}</span>
            {#if releaseYear(album)}<span class="muted small">{releaseYear(album)}</span>{/if}
          </a>
          <div class="corner"><LikeButton kind="album" id={album.id} name={album.title} size={18} /></div>
        </div>
      {/each}
    </ScrollRow>
  {/if}
  {#if artist.appears_on.length}
    <h2>{t('go.appears_on')}</h2>
    <ScrollRow gap={12}>
      {#each artist.appears_on as album (album.id)}
        <div class="tile-wrap">
          <a class="tile" href="#/album/{album.id}">
            <Art hash={album.art_hash} size={120} />
            <span class="small">{album.title}</span>
          </a>
          <div class="corner"><LikeButton kind="album" id={album.id} name={album.title} size={18} /></div>
        </div>
      {/each}
    </ScrollRow>
  {/if}
  {#if similar.length}
    <h2>{t('artist.similar')}</h2>
    <ScrollRow>
      {#each similar as other (other.id)}
        <div class="tile-wrap">
          <a class="other" href="#/artist/{other.id}">
            <Art hash={other.art_hash} size={96} round={999} letter={other.name.charAt(0).toUpperCase()} />
            <span class="small">{other.name}</span>
          </a>
          <div class="corner round"><LikeButton kind="artist" id={other.id} name={other.name} size={18} /></div>
        </div>
      {/each}
    </ScrollRow>
  {/if}
  {#if artist.bio}<p class="bio muted">{artist.bio}</p>{/if}
{/if}

<style>
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .more {
    display: flex;
    justify-content: center;
    width: 100%;
    margin-top: 8px;
    text-decoration: none;
  }

  .tile-wrap {
    position: relative;
    flex: none;
  }

  /* The heart sits on the picture's corner. */
  .corner {
    position: absolute;
    top: 4px;
    right: 4px;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.45);
  }

  .corner.round {
    top: 0;
    right: 0;
  }

  .corner :global(button:not(.liked)) {
    color: #fff;
  }

  header {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 12px;
  }

  h1 {
    margin: 0;
  }

  h2 {
    margin: 18px 0 8px;
    font-size: 1.05rem;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .icon.liked {
    color: var(--accent);
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 4px;
    color: inherit;
    text-decoration: none;
  }

  .tile span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .other {
    flex: none;
    width: 96px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    color: inherit;
    text-align: center;
    text-decoration: none;
  }

  .other span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bio {
    margin-top: 20px;
    white-space: pre-line;
  }
</style>
