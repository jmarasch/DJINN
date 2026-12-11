<script lang="ts">
  import { t } from '../../lib/i18n.svelte'
  import Art from '../../lib/Art.svelte'
  import { duration } from '../../lib/format'
  import Icon from '../../lib/Icon.svelte'
  import { toast } from '../../lib/state.svelte'
  import {
    clearAll,
    clearUpcoming,
    moveInQueue,
    current,
    cycleRepeat,
    isAdded,
    jumpTo,
    isBlocked,
    likes,
    next,
    nextPlayLess,
    player,
    previous,
    removeAt,
    seek,
    setShuffle,
    toggle,
    toggleLike,
    livePosition,
  } from '../player.svelte'
  import { ui } from '../ui.svelte'
  import { api } from '../../lib/api'
  import LyricsView from '../../lib/LyricsView.svelte'
  import type { Lyrics } from '../../lib/types'
  import NeverPlayNow from '../NeverPlayNow.svelte'

  const song = $derived(current())

  // Never play this again: the song waits while the question is open.
  let asking = $state<{ resume: boolean } | null>(null)
  function askNever() {
    const resume = player.playing
    if (resume) toggle()
    asking = { resume }
  }
  const neverLit = $derived(
    !!song &&
      (isBlocked('track', song.id) ||
        (song.album_id !== null && isBlocked('album', song.album_id)) ||
        (song.artist_id !== null && isBlocked('artist', song.artist_id))),
  )

  // Lyrics under the controls, opened or closed on this device.
  // Narrow screens open the lyrics full screen, and don't start that way.
  let narrow = $state(matchMedia('(max-width: 899px)').matches)
  $effect(() => {
    const query = matchMedia('(max-width: 899px)')
    const update = () => (narrow = query.matches)
    query.addEventListener('change', update)
    return () => query.removeEventListener('change', update)
  })
  let lyricsOpen = $state(readLyricsOpen() && !matchMedia('(max-width: 899px)').matches)
  let lyrics = $state<Lyrics | null | undefined>(undefined)
  function readLyricsOpen(): boolean {
    try {
      return localStorage.getItem('go-lyrics-open') === '1'
    } catch {
      return false
    }
  }
  function toggleLyrics() {
    lyricsOpen = !lyricsOpen
    try {
      if (!narrow) localStorage.setItem('go-lyrics-open', lyricsOpen ? '1' : '0')
    } catch {
      // Not remembered.
    }
  }
  $effect(() => {
    const id = song?.id
    if (!lyricsOpen || id == null) return
    lyrics = undefined
    let live = true
    api
      .trackLyrics(id)
      .then((found) => {
        if (live) lyrics = found
      })
      .catch(() => {
        if (live) lyrics = null
      })
    return () => {
      live = false
    }
  })

  function clear(clearing: () => () => void) {
    toast(t('player.queue_cleared'), false, { label: t('rq.undo'), run: clearing() })
  }
  const upNext = $derived(player.queue.slice(player.index + 1))

  // Dragging a song in Up next by its handle: the row follows the finger, and
  // the queue only changes when it's let go.
  let dragging = $state<number | null>(null)
  let dragY = $state(0)
  let dragStart = 0
  let rowHeight = 56

  function dragBegin(e: PointerEvent, i: number) {
    const handle = e.currentTarget as HTMLElement
    handle.setPointerCapture(e.pointerId)
    rowHeight = handle.closest('.queued')?.getBoundingClientRect().height ?? rowHeight
    dragStart = e.clientY
    dragY = 0
    dragging = i
  }

  function dragMove(e: PointerEvent) {
    if (dragging !== null) dragY = e.clientY - dragStart
  }

  function dragEnd() {
    if (dragging === null) return
    const from = dragging
    const places = Math.round(dragY / rowHeight)
    dragging = null
    dragY = 0
    if (places) moveInQueue(player.index + 1 + from, player.index + 1 + from + places)
  }

  /** The same with arrow keys, for anyone not using a pointer. */
  function dragKey(e: KeyboardEvent, i: number) {
    const by = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0
    if (!by) return
    e.preventDefault()
    moveInQueue(player.index + 1 + i, player.index + 1 + i + by)
  }
  const time = (s: number) => duration(s * 1000)
</script>

<svelte:window
  onkeydown={(e) => {
    if (lyricsOpen && narrow && e.key === 'Escape') toggleLyrics()
  }}
/>

{#if lyricsOpen && narrow && song}
  <div class="lyrics-screen" role="dialog" aria-modal="true" aria-label={t('playing.lyrics')}>
    <header>
      <button class="close" aria-label={t('nav.back')} onclick={toggleLyrics}><Icon name="back" size={24} /></button>
      <div class="who">
        <strong class="ellipsis">{song.title}</strong>
        <span class="muted small ellipsis">{song.artist ?? ''}</span>
      </div>
    </header>
    <div class="body"><LyricsView {lyrics} position={livePosition} big {song} /></div>
  </div>
{/if}

<div class="playing-page">
  {#if song}
    <section class="now">
      <Art hash={song.art_hash} size={300} round={12} />
      <div class="names">
        <div class="big-title">{song.title}</div>
        <div class="muted">
          {#if song.artist_id}<a href="#/artist/{song.artist_id}">{song.artist}</a>{:else}{song.artist ?? ''}{/if}
          {#if song.album_id}
            · <a href="#/album/{song.album_id}">{song.album}</a>
          {/if}
        </div>
      </div>
      <input
        class="seek"
        type="range"
        min="0"
        max={player.duration || 0}
        step="1"
        value={player.position}
        oninput={(e) => seek(Number(e.currentTarget.value))}
        aria-label={t('gnp.position')}
      />
      <div class="times muted small"><span>{time(player.position)}</span><span>{time(player.duration)}</span></div>
      <div class="controls">
        <button
          class="icon"
          class:on={player.shuffle}
          aria-pressed={player.shuffle}
          aria-label={t('player.shuffle')}
          onclick={() => setShuffle(!player.shuffle)}
        >
          <Icon name="shuffle" />
        </button>
        <button class="icon" aria-label={t('player.previous')} onclick={previous}><Icon name="previous" size={30} /></button>
        <button class="icon play" aria-label={player.playing ? t('player.pause') : t('player.play')} onclick={toggle}>
          <Icon name={player.playing ? 'pause' : 'play'} size={36} />
        </button>
        <button class="icon" aria-label={t('player.next')} onclick={next}><Icon name="skip" size={30} /></button>
        <button
          class="icon"
          class:on={player.repeat !== 'off'}
          aria-label={t('gnp.repeat', { mode: t(`gnp.repeat_${player.repeat}`) })}
          onclick={cycleRepeat}
        >
          <Icon name={player.repeat === 'one' ? 'repeat-one' : 'repeat'} />
        </button>
      </div>
      <div class="extras">
        <button class="small-button" class:on={likes.track.has(song.id)} onclick={() => toggleLike('track', song.id)}>
          <Icon name={likes.track.has(song.id) ? 'heart' : 'heart-outline'} size={18} />
          {likes.track.has(song.id) ? t('gnp.liked') : t('player.like')}
        </button>
        <button class="small-button" class:on={lyricsOpen} aria-pressed={lyricsOpen} onclick={toggleLyrics}>
          <Icon name="lyrics" size={18} /> {t('playing.lyrics')}
        </button>
        <button
          class="small-button"
          title={t('gnp.less_title')}
          onclick={nextPlayLess}
        >
          <Icon name="thumb-down" size={18} /> {t('gnp.less')}
        </button>
        <button class="small-button" onclick={() => (ui.menu = song)}>{t('gnp.more')}</button>
        {#if player.downloadUrl}<a class="button small-button" href={player.downloadUrl} download>{t('menu.download')}</a>{/if}
        <!-- Off at the far side, away from the others, so it isn't hit by accident. -->
        <button
          class="small-button never"
          class:lit={neverLit}
          aria-label={t('gb.now_button')}
          title={t('gb.now_button')}
          onclick={askNever}
        >
          <Icon name="heart-off" size={18} />
        </button>
      </div>
      {#if asking}
        <NeverPlayNow {song} resume={asking.resume} onclose={() => (asking = null)} />
      {/if}
      {#if lyricsOpen && !narrow}
        <div class="lyrics-card"><LyricsView {lyrics} position={livePosition} {song} /></div>
      {/if}
    </section>

    <section class="queue">
      <div class="queue-head">
        <h2>{t('player.up_next')}{#if player.radio}{' '}<span class="muted small">{player.wild ? t('gnp.wild') : t('gnp.radio')}</span>{/if}</h2>
        {#if upNext.length}
          <button class="small-button" onclick={() => clear(clearUpcoming)}>{t('player.clear_upcoming')}</button>
          <button class="small-button" onclick={() => clear(clearAll)}>{t('player.clear_all')}</button>
        {/if}
      </div>
      {#each upNext as track, i (`${track.id}-${player.index + 1 + i}`)}
        <div class="queued" class:dragging={dragging === i} style:transform={dragging === i ? `translateY(${dragY}px)` : null}>
          <button
            class="icon drag"
            aria-label={t('player.move', { title: track.title })}
            title={t('gnp.drag')}
            onpointerdown={(e) => dragBegin(e, i)}
            onpointermove={dragMove}
            onpointerup={dragEnd}
            onpointercancel={dragEnd}
            onkeydown={(e) => dragKey(e, i)}
          >
            <Icon name="drag" size={18} />
          </button>
          <button class="queued-song" onclick={() => jumpTo(player.index + 1 + i)}>
            <span class="title">{track.title}</span>
            <span class="muted small">{track.artist ?? ''}{#if isAdded(track)}{' · '}<span class="added">{t('gnp.added')}</span>{/if}</span>
          </button>
          <button class="icon" aria-label={t('gnp.remove', { title: track.title })} onclick={() => removeAt(player.index + 1 + i)}>
            <Icon name="close" size={18} />
          </button>
        </div>
      {:else}
        <p class="muted">{player.repeat === 'all' ? t('gnp.starts_over') : t('gnp.nothing_after')}</p>
      {/each}
    </section>
  {:else}
    <section class="empty">
      <img src="/images/nothing-playing.webp" alt="" />
      <h2>{t('gnp.nothing')}</h2>
      <p class="muted">{t('gnp.find')}</p>
      <a class="button primary" href="#/search">{t('gnp.explore')}</a>
    </section>
  {/if}
</div>

<style>
  .playing-page {
    position: relative;
    isolation: isolate;
    min-height: calc(100dvh - 140px);
    padding: 18px 0 36px;
  }


  .now {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    max-width: 540px;
    margin: 0 auto;
  }

  .now :global(.art) {
    width: min(300px, 100%) !important;
    height: auto !important;
    aspect-ratio: 1;
  }

  .names {
    width: 100%;
    text-align: center;
  }

  .big-title {
    font-size: 1.35rem;
    font-weight: 600;
  }

  .seek {
    width: 100%;
    accent-color: var(--accent);
  }

  .times {
    display: flex;
    justify-content: space-between;
    width: 100%;
    margin-top: -8px;
    font-variant-numeric: tabular-nums;
  }

  .controls, .extras {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  /* Pushed to the row's far end, wherever the row wraps. */
  .extras {
    position: relative;
  }

  .extras .never {
    margin-left: auto;
    color: var(--muted);
  }

  .extras .never:not(.lit) :global(.ban) {
    fill: currentColor;
  }

  .extras .never.lit {
    color: var(--text);
    border-color: var(--bad);
  }

  .icon {
    flex: none;
    width: 44px;
    min-height: 44px;
    padding: 0;
    background: transparent;
    color: var(--text);
  }

  .icon.on, .small-button.on, .added {
    color: var(--accent);
  }

  .play {
    width: 64px;
    min-height: 64px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-text);
  }

  .queue {
    max-width: 540px;
    margin: 30px auto 0;
  }

  h2 {
    margin: 0 0 8px;
    font-size: 1.1rem;
  }

  .queue-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }

  .queue-head h2 {
    flex: 1;
    margin: 0;
  }

  .queued {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--line);
  }

  .queued.dragging {
    position: relative;
    z-index: 2;
    background: var(--surface-2);
    box-shadow: 0 4px 14px rgb(0 0 0 / 35%);
  }

  /* A finger on the handle moves the song, not the page. */
  .drag {
    touch-action: none;
    cursor: grab;
    color: var(--muted);
  }

  .queued-song {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    padding: 10px 4px;
    background: transparent;
    color: inherit;
    text-align: left;
  }

  .title {
    overflow: hidden;
    max-width: 100%;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }

  .empty img {
    width: min(240px, 70vw);
    height: auto;
  }

  .lyrics-card {
    margin-top: 8px;
    padding: 12px;
    border: 1px solid var(--edge);
    border-radius: 14px;
    background: var(--card-bg);
    box-shadow: var(--glow);
  }

  /* Lyrics full screen on narrow screens. */
  .lyrics-screen {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    flex-direction: column;
    padding: calc(10px + env(safe-area-inset-top)) 16px calc(10px + env(safe-area-inset-bottom));
    background: color-mix(in srgb, var(--bg) 94%, transparent);
    backdrop-filter: blur(14px);
  }

  .lyrics-screen header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--edge);
  }

  .lyrics-screen .close {
    flex: none;
    width: 40px;
    min-height: 40px;
    padding: 0;
    border: 1px solid var(--edge);
    border-radius: 12px;
    background: var(--surface-2);
  }

  .lyrics-screen .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .lyrics-screen .ellipsis {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .lyrics-screen .body {
    flex: 1;
    min-height: 0;
    padding-top: 8px;
  }
</style>
