<script lang="ts">
  import MoodDial from '../lib/MoodDial.svelte'
  import { locale, t } from '../lib/i18n.svelte'
  import { onMount } from 'svelte'
  import { api } from '../lib/api'
  import Art from '../lib/Art.svelte'
  import Credits from '../lib/Credits.svelte'
  import { byline, duration } from '../lib/format'
  import Icon from '../lib/Icon.svelte'
  import {
    app,
    askedBy,
    cancelRequest,
    involvement,
    currentPosition,
    isAdmin,
    myRequest,
    signInAsHost,
    playingFrom, toast,
  } from '../lib/state.svelte'
  import { checkPlayHere, playHere, startPlayHere, stopPlayHere } from '../lib/playHere.svelte'
  import Heart from '../lib/Heart.svelte'
  import LyricsView from '../lib/LyricsView.svelte'
  import type { Lyrics } from '../lib/types'

  const current = $derived(app.nowPlaying.current)
  const next = $derived(app.nowPlaying.up_next)
  // Wide screens give requests a column of their own: the card grows with
  // the list down to the bottom of the window and fades out what doesn't fit,
  // so only the lyrics ever scroll.
  let wide = $state(matchMedia('(min-width: 1280px)').matches)
  $effect(() => {
    const query = matchMedia('(min-width: 1280px)')
    const update = () => (wide = query.matches)
    query.addEventListener('change', update)
    return () => query.removeEventListener('change', update)
  })
  let side = $state<HTMLElement>()
  let clipped = $state(false)
  $effect(() => {
    const el = side
    if (!el) return
    const check = () => (clipped = el.scrollHeight > el.clientHeight + 1)
    const watch = new ResizeObserver(check)
    watch.observe(el)
    for (const child of el.children) watch.observe(child)
    const changes = new MutationObserver(() => {
      for (const child of el.children) watch.observe(child)
      check()
    })
    changes.observe(el, { childList: true, subtree: true })
    check()
    return () => {
      watch.disconnect()
      changes.disconnect()
    }
  })
  /** Auto mix songs after the requests, in the room the requests leave. */
  const SHOWN = $derived(wide ? 40 : 6)
  const autoNext = $derived(
    [
      ...(next && next.source !== 'request' && next.track.id !== current?.track.id ? [next] : []),
      ...(app.nowPlaying.later ?? []),
    ].slice(0, Math.max(0, SHOWN - app.queue.length)),
  )
  const total = $derived(current?.track.duration_ms ?? 0)
  let position = $state(0)
  let volume = $state(app.player.volume)
  let confirmEnd = $state(false)

  async function endParty() {
    confirmEnd = false
    await control(api.endParty)
  }

  // Lyrics under the cover whenever the song has some.
  let lyrics = $state<Lyrics | null | undefined>(undefined)
  const hasLyrics = $derived(!!lyrics && !lyrics.instrumental && !!(lyrics.lines?.length || lyrics.plain))
  $effect(() => {
    const id = current?.track.id
    lyrics = undefined
    if (id == null) return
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

  // Narrow screens show the lyrics as a button that opens them full screen.
  let narrow = $state(matchMedia('(max-width: 899px)').matches)
  let lyricsFull = $state(false)
  $effect(() => {
    const query = matchMedia('(max-width: 899px)')
    const update = () => (narrow = query.matches)
    query.addEventListener('change', update)
    return () => query.removeEventListener('change', update)
  })
  $effect(() => {
    if (!hasLyrics || !narrow) lyricsFull = false
  })

  // How many people have the app open in this room.
  let people = $state(0)
  async function loadPeople() {
    try {
      people = (await api.roomPeople()).count
    } catch {
      // The count is a nicety; leave it as it was.
    }
  }

  onMount(() => {
    void checkPlayHere()
    void loadPeople()
    // Again soon: this page's own connection isn't open at the first look.
    const soon = setTimeout(() => void loadPeople(), 1500)
    const counting = setInterval(() => void loadPeople(), 15_000)
    let frame = 0
    const tick = () => {
      position = Math.min(currentPosition(), total || Infinity)
      frame = requestAnimationFrame(tick)
    }
    tick()
    return () => {
      cancelAnimationFrame(frame)
      clearInterval(counting)
      clearTimeout(soon)
    }
  })

  // Follow changes made elsewhere.
  $effect(() => {
    volume = app.player.volume
  })

  let volumeTimer: ReturnType<typeof setTimeout>
  function onVolume() {
    clearTimeout(volumeTimer)
    volumeTimer = setTimeout(() => control(() => api.setVolume(volume)), 120)
  }

  async function control(action: () => Promise<void>) {
    try {
      await action()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    }
  }

  // Skip votes: whoever requested the song alone can skip it; others vote
  // when the host has skip voting on.
  const soleRequester = $derived(
    !!current && current.requested_by_id === app.me?.id && !current.backers.length,
  )
  const canVote = $derived(!!current && !isAdmin() && (soleRequester || app.player.skip_votes_needed > 0))
  const voted = $derived(app.player.skip_voters.includes(app.me?.id ?? -1))
  const resting = $derived(!soleRequester && app.player.skip_resting.includes(app.me?.id ?? -1))

  async function voteSkip() {
    try {
      const { skipped } = await api.skipVote()
      toast(skipped ? t('playing.skipped') : t('playing.vote_counted'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('playing.vote_failed'), true)
    }
  }

  const requesters = $derived(
    current?.requested_by ? [current.requested_by, ...current.backers] : [],
  )
  const requesterText = $derived(
    requesters.length < 2
      ? requesters.join('')
      : t('np3.and', { list: requesters.slice(0, -1).join(', '), last: requesters[requesters.length - 1] }),
  )

</script>

<svelte:window
  onkeydown={(e) => {
    if (lyricsFull && e.key === 'Escape') lyricsFull = false
  }}
/>

{#if lyricsFull && current}
  <div class="lyrics-screen" role="dialog" aria-modal="true" aria-label={t('playing.lyrics')}>
    <header>
      <button class="close" aria-label={t('nav.back')} onclick={() => (lyricsFull = false)}>
        <Icon name="back" size={24} />
      </button>
      <div class="who">
        <strong class="ellipsis">{current.track.title}</strong>
        <span class="muted small ellipsis">{byline(current.track.artist)}</span>
      </div>
    </header>
    <div class="body"><LyricsView {lyrics} position={currentPosition} big song={current.track} /></div>
  </div>
{/if}

<div class="playing-page">
<div class="top">
  {#if app.player.playlist}
    <a
      class="source"
      href={app.player.playlist.id < 0 ? '#/playlists' : `#/playlist/${app.player.playlist.id}`}
      class:plain={!isAdmin()}
    >
      <Icon name={app.player.playlist.shuffle ? 'shuffle' : 'ordered'} size={16} />
      {playingFrom(app.player.playlist)}
    </a>
  {:else}
    <span></span>
  {/if}
  <div class="display-actions screen-tools">
    <a class="button" href={app.room > 1 ? `/tv?room=${app.room}` : '/tv'} title={t('np3.tv_title')}>{t('np3.tv')}</a>
    <a
      class="button"
      href={app.room > 1 ? `/visualizer?room=${app.room}` : '/visualizer'}
      title={t('np3.viz_title')}>{t('np3.viz')}</a
    >
    <a
      class="button"
      href={app.room > 1 ? `/lyrics?room=${app.room}` : '/lyrics'}
      title={t('np3.lyrics_title')}>{t('np3.lyrics')}</a
    >
  </div>
</div>

{#snippet wave(side: string)}
  <svg class="wave {side}" width="56" height="60" viewBox="0 0 56 60" aria-hidden="true">
    {#each [8, 18, 30, 44, 26, 38, 16, 10] as h, i (i)}
      <rect x={side === 'left' ? i * 7 : 49 - i * 7} y={30 - h / 2} width="3" height={h} rx="1.5" />
    {/each}
  </svg>
{/snippet}

<div class="stage" class:with-lyrics={!!current && hasLyrics && !narrow}>
  <!-- The room and who's here, then the cover. -->
  <div class="art">
    {#if app.rooms.length > 1 || people > 0}
      <div class="pills">
        {#if app.rooms.length > 1}
          <span class="room-pill"><Icon name="home" size={14} /> {app.rooms.find((r) => r.id === app.room)?.name ?? ''}</span>
        {/if}
        {#if people > 0}
          <span class="room-pill people" title={t('playing.people_here', { n: people })}>
            <Icon name="person" size={14} />
            {people}
            <span class="bars" aria-hidden="true"><i></i><i></i><i></i></span>
          </span>
        {/if}
      </div>
    {/if}
    {#if current}
      <div class="cover">
        <span class="disc" aria-hidden="true"></span>
        {@render wave('left')}
        <Art hash={current.track.art_hash} size={420} round={16} />
        {@render wave('right')}
      </div>
      {#if hasLyrics && narrow}
        <button class="lyrics-button" onclick={() => (lyricsFull = true)}>
          <Icon name="book" size={22} /> {t('playing.lyrics')}
        </button>
      {/if}
    {/if}
  </div>

  <!-- The song, then its lyrics down to the bottom of the window. -->
  <section class="song-info">
  {#if current}
    <span class="label">{app.player.state === 'paused' ? t('playing.paused') : t('playing.now_playing')}</span>
    <h1 class="title">{current.track.title}</h1>
    <p class="artist">
      {#if current.track.credits.length || current.track.artist}
        <Credits track={current.track} />
      {:else}
        {t('common.unknown_artist')}
      {/if}
      {#if current.track.album_id}
        · <a href="#/album/{current.track.album_id}">{current.track.album}</a>
      {/if}
    </p>
    {#if requesterText}
      <p class="badge"><Icon name="person" size={18} /> {t('playing.requested_by', { name: requesterText })}</p>
    {/if}
    <div class="progress" role="progressbar" aria-valuenow={position} aria-valuemax={total}>
      <div class="fill" style:width="{total ? (position / total) * 100 : 0}%"></div>
    </div>
    <div class="times">
      <span>{duration(position)}</span>
      <span>{duration(total)}</span>
    </div>
    {#if canVote}
    <div class="actions">
      <button class="skip-vote" disabled={voted || resting} onclick={voteSkip}>
        <Icon name="skip" size={18} />
        {#if soleRequester}
          {t('playing.skip_mine')}
        {:else if resting}
          {t('playing.skip_resting')}
        {:else if voted}
          {t('playing.voted', { votes: app.player.skip_votes, needed: app.player.skip_votes_needed })}
        {:else}
          {t('playing.vote_skip')}{app.player.skip_votes
            ? ` · ${t('playing.votes_of', { votes: app.player.skip_votes, needed: app.player.skip_votes_needed })}`
            : ''}
        {/if}
      </button>
    </div>
    {/if}
  {:else}
    <div class="idle">
      <img src="/images/nothing-playing.webp" alt="" />
      <h1>{t('playing.nothing')}</h1>
      <p class="muted">
        {app.output.error ? t('playing.output_problem', { error: app.output.error }) : t('playing.nothing_hint')}
      </p>
      <a class="button primary" href="#/search">{t('common.find_a_song')}</a>
    </div>
  {/if}

  {#if current && hasLyrics && !narrow}
    <div class="lyrics-slot">
      <div class="lyrics-fill"><LyricsView {lyrics} position={currentPosition} song={current.track} fill /></div>
    </div>
  {/if}
  </section>

  <!-- Tune in, the mood dial and the host's controls, under the cover. -->
  <div class="controls-column">
  {#if playHere.url}
    <div class="play-here">
      <button
        class="tune neon"
        class:on={playHere.on}
        class:waiting={playHere.on && playHere.waiting}
        aria-pressed={playHere.on}
        onclick={() => (playHere.on ? stopPlayHere() : startPlayHere())}
      >
        <Icon name="headphones" size={30} />
        <span class="tune-text">
          <strong>{t('playing.tune_in')}</strong>
          <small>
            {#if playHere.on}
              {playHere.waiting ? t('playing.tune_in_connecting') : t('playing.tune_in_on')}
            {:else}
              {t('playing.tune_in_hint')}
            {/if}
          </small>
        </span>
        <svg class="tune-wave" width="70" height="28" viewBox="0 0 70 28" aria-hidden="true">
          {#each [6, 12, 20, 10, 24, 14, 8, 18, 12, 6, 10, 4] as h, i (i)}
            <rect x={i * 6} y={14 - h / 2} width="2.4" height={h} rx="1.2" />
          {/each}
        </svg>
      </button>
    </div>
  {/if}

  <MoodDial />

  {#if isAdmin()}
    <div class="admin-controls">
    <div class="controls">
      {#if app.player.state !== 'playing'}
        <button class="round big" aria-label={t('player.play')} onclick={() => control(api.play)}>
          <Icon name="play" size={32} />
        </button>
      {:else}
        <button class="round big" aria-label={t('player.pause')} onclick={() => control(api.pause)}>
          <Icon name="pause" size={32} />
        </button>
      {/if}
      <button
        class="round"
        aria-label={t('np3.start_over')}
        title={t('np3.start_over_title')}
        disabled={!current}
        onclick={() => control(api.startOver)}
      >
        <Icon name="previous" size={26} />
      </button>
      <button class="round" aria-label={t('np3.skip')} title={t('np3.skip')} disabled={!current} onclick={() => control(api.skip)}>
        <Icon name="skip" size={26} />
      </button>
      <button
        class="round dislike"
        aria-label={t('np3.skip_less')}
        title={t('np3.skip_less_title')}
        disabled={!current}
        onclick={() => control(api.skipLess)}
      >
        <Icon name="thumb-down" size={24} />
      </button>
    </div>
    <div class="audio">
      <label class="volume">
        <span class="row-label">{t('np3.volume')} <span class="muted">{volume}</span></span>
        <input type="range" min="0" max="100" bind:value={volume} oninput={onVolume} />
      </label>
      <p class="small muted">
        {#if app.output.error}
          <span class="error">{t('np3.output_problem', { error: app.output.error })}</span>
        {:else if app.output.device}
          {app.output.device} · {((app.output.sample_rate ?? 0) / 1000).toLocaleString(locale.code)} kHz
        {:else}
          {t('np3.no_output')}
        {/if}
      </p>
    </div>
    <div class="end-party">
      {#if confirmEnd}
        <span class="small">
          {t('np3.end_q')}
        </span>
        <button class="danger" onclick={endParty}>{t('np3.end')}</button>
        <button onclick={() => (confirmEnd = false)}>{t('common.cancel')}</button>
      {:else}
        <button
          title={t('np3.end_title')}
          onclick={() => (confirmEnd = true)}
        >
          {t('np3.end')}
        </button>
      {/if}
    </div>
    </div>
  {/if}
  </div>

  <aside class="side neon" class:clipped bind:this={side}>
    <h2>{t('playing.requests')}</h2>
    {#if app.queue.length}
      <ol class="queue-list">
        {#each app.queue.slice(0, SHOWN) as item, i (item.id)}
          {@const mine = myRequest(item.track.id)}
          <li>
            <span class="num">{i + 1}</span>
            <Art hash={item.track.art_hash} size={56} />
            <div class="text">
              <div class="ellipsis">{item.track.title}</div>
              <div class="muted small ellipsis">{byline(item.track.artist)}</div>
              <div class="small requester">{askedBy(item)}</div>
            </div>
            {#if mine}
              <button class="cancel" onclick={() => cancelRequest(mine.id)}>
                {involvement(mine) === 'backer' ? t('playing.step_back') : t('common.cancel')}
              </button>
            {/if}
          </li>
        {/each}
      </ol>
      {#if app.queue.length > SHOWN}<p class="muted small">{t('playing.and_more', { n: app.queue.length - SHOWN })}</p>{/if}
    {:else}
      <p class="muted small">{t('playing.no_requests')}</p>
    {/if}

    {#if autoNext.length}
      <h2 class="coming">{t('playing.coming_up')}</h2>
      {#each autoNext as entry, i (`${entry.track.id}-${i}`)}
        <div class="next-row">
          <Art hash={entry.track.art_hash} size={40} />
          <div class="text">
            <div class="ellipsis">{entry.track.title}</div>
            <div class="muted small ellipsis">{byline(entry.track.artist)}</div>
          </div>
          <Heart kind="track" id={entry.track.id} name={entry.track.title} />
        </div>
      {/each}
    {/if}
  </aside>
</div>

  {#if !isAdmin()}
    <p class="host-link">
      {#if app.me?.role === 'guest'}
        {t('playing.in_as', { name: app.me.display_name ?? '' })}
        <button onclick={signInAsHost}>{t('join.host_sign_in')}</button>
      {:else}
        {t('playing.signed_in_as', { name: app.me?.username ?? '' })} <a href="#/account">{t('playing.your_account')}</a>
      {/if}
    </p>
  {/if}
</div>

<style>
  .playing-page {
    position: relative;
    isolation: isolate;
    min-height: calc(100dvh - 120px);
  }

  /* Cover and controls on the left, the song and its lyrics in the middle,
     requests below (or on the right on wide screens). The outer columns
     keep their size; the middle one takes what's left. */
  .stage {
    display: grid;
    grid-template-columns: minmax(200px, 260px) minmax(0, 1fr);
    grid-template-rows: auto 1fr auto;
    grid-template-areas:
      'art info'
      'ctl info'
      'side side';
    /* Room for the record peeking out from behind the cover. */
    column-gap: clamp(44px, 4vw, 60px);
    row-gap: 4px;
    margin-top: 24px;
  }

  .art {
    grid-area: art;
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .song-info {
    grid-area: info;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .controls-column {
    grid-area: ctl;
    min-width: 0;
  }

  .pills {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  /* The lyrics take whatever height the column has left. */
  .lyrics-slot {
    position: relative;
    flex: 1 1 0;
    min-height: 320px;
    margin-top: 18px;
  }

  .lyrics-fill {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }

  .play-here {
    margin-top: 12px;
    text-align: left;
  }

  .tune {
    display: flex;
    width: 100%;
    justify-content: flex-start;
    gap: 14px;
    min-height: 72px;
    padding: 12px 18px;
    border-radius: 16px;
    color: var(--accent);
    text-align: left;
  }

  .tune-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .tune-text strong {
    color: var(--text);
    font-size: 1.15rem;
  }

  .tune-text small {
    color: var(--muted);
    font-size: 0.875rem;
  }

  .tune-wave {
    flex: none;
    fill: var(--accent);
    opacity: 0.55;
  }

  .play-here .tune.on {
    border-color: var(--edge-strong);
    box-shadow: var(--glow-strong);
  }

  .play-here .tune.waiting {
    animation: tuning 1.2s ease-in-out infinite alternate;
  }

  @keyframes tuning {
    to {
      box-shadow: 0 0 4px var(--accent);
      opacity: 0.75;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .play-here .tune.waiting {
      animation: none;
    }
  }



  .skip-vote {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 52px;
    padding: 0 18px;
    border: 1px solid var(--edge-strong);
    border-radius: 14px;
    background: var(--accent);
    color: var(--accent-text);
    font-size: 1.05rem;
    font-weight: 700;
    box-shadow: var(--glow-strong);
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 40px;
  }

  /* From 900 px the display buttons sit in the bottom right corner, like
     the buttons on the screens they open (the global .screen-tools look).
     Phones have the tab bar there, so they keep them at the top. */
  .playing-page {
    padding-bottom: 56px;
  }

  @media (max-width: 899px) {
    .playing-page {
      padding-bottom: 0;
    }

    .display-actions {
      position: static;
      max-width: none;
      gap: 8px;
    }

    .display-actions .button {
      min-height: 34px;
      padding: 7px 10px;
      border: 0;
      border-radius: 999px;
      background: var(--surface);
      backdrop-filter: none;
      color: var(--muted);
      font-size: 0.8125rem;
    }
  }

  .room-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 0 12px;
    border: 1px solid var(--edge);
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--glow);
    color: var(--text);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  /* Three small bars that move, so the room feels alive. */
  .bars {
    display: inline-flex;
    align-items: flex-end;
    gap: 2px;
    height: 12px;
  }

  .bars i {
    width: 2px;
    height: 100%;
    border-radius: 1px;
    background: var(--accent-2);
    transform-origin: bottom;
    animation: bounce 1.1s ease-in-out infinite;
  }

  .bars i:nth-child(2) {
    animation-delay: 0.25s;
  }

  .bars i:nth-child(3) {
    animation-delay: 0.5s;
  }

  @keyframes bounce {
    0%,
    100% {
      transform: scaleY(0.3);
    }
    50% {
      transform: scaleY(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .bars i {
      animation: none;
    }
  }

  .lyrics-button {
    gap: 8px;
    min-height: 48px;
    border: 1px solid var(--edge);
    border-radius: 14px;
    background: var(--card-bg);
    box-shadow: var(--glow);
    color: var(--text);
    font-weight: 600;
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

  /* The host's buttons and volume, in a neon card. */
  .admin-controls {
    margin-top: 14px;
    padding: 4px 16px 14px;
    border: 1px solid var(--edge);
    border-radius: 16px;
    background: var(--card-bg);
    box-shadow: var(--glow);
  }

  .dislike {
    color: var(--muted);
  }

  .end-party {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
  }

  .dislike:hover:not(:disabled) {
    color: var(--bad);
  }

  .source {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--surface);
    color: var(--muted);
    font-size: 0.8125rem;
    text-decoration: none;
  }

  .source.plain {
    pointer-events: none;
  }


  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    margin: 18px 0 8px;
  }

  .actions > :only-child {
    grid-column: 1 / -1;
    justify-self: start;
  }

  /* A record peeking out behind the cover, as on a turntable. */
  .disc {
    position: absolute;
    inset: 0 -12% 0 12%;
    border-radius: 50%;
    background:
      radial-gradient(circle, #2a2140 0 9%, #0d0a14 9.5% 12%, transparent 12.5%),
      repeating-radial-gradient(circle, #15111f 0 2px, #1d1729 2px 4px);
    box-shadow:
      0 0 0 1px rgb(180 140 255 / 0.25),
      0 0 30px rgb(180 140 255 / 0.15);
  }

  .wave {
    display: none;
    position: absolute;
    top: 50%;
    fill: var(--accent);
    filter: drop-shadow(0 0 5px rgb(180 140 255 / 0.7));
    transform: translateY(-50%);
  }

  .wave.left {
    right: calc(100% + 8px);
  }

  .wave.right {
    left: calc(100% + 26px);
  }

  .num {
    flex: none;
    width: 18px;
    color: var(--muted);
    font-weight: 600;
    text-align: center;
  }

  .cover {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
  }

  .cover :global(.art) {
    position: relative;
    z-index: 1;
    width: 100% !important;
    height: 100% !important;
    border: 1px solid var(--edge-strong);
    box-shadow:
      0 16px 48px rgb(0 0 0 / 0.45),
      0 0 24px rgb(180 140 255 / 0.3);
  }

  .title {
    margin: 8px 0 10px;
    font-size: clamp(1.75rem, 3vw, 3rem);
    line-height: 1.1;
    overflow-wrap: anywhere;
  }

  .artist {
    margin: 0;
    color: var(--accent);
    font-size: 1.25rem;
  }

  .artist a {
    color: inherit;
  }

  .badge {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    margin: 16px 0 0;
    padding: 6px 16px;
    border: 1px solid var(--edge);
    border-radius: 12px;
    background: var(--surface-2);
    color: var(--muted);
    font-size: 0.95rem;
  }

  .progress {
    width: 100%;
    height: 8px;
    margin-top: 22px;
    border-radius: 4px;
    background: var(--surface-3);
    overflow: hidden;
  }

  .fill {
    height: 100%;
    border-radius: 4px;
    background: linear-gradient(90deg, #9b6dff, var(--accent));
    box-shadow: 0 0 12px rgb(180 140 255 / 0.7);
  }

  .times {
    width: 100%;
    display: flex;
    justify-content: space-between;
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  .idle {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 36px 0 16px;
    color: var(--muted);
  }

  .idle img {
    width: min(210px, 58vw);
    height: auto;
  }

  .idle h1 {
    color: var(--text);
    margin: 8px 0 0;
  }

  /* One row in the left column, whatever its width. */
  .controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    margin-top: 14px;
  }

  @media (max-width: 1279px) {
    .controls button.round {
      width: 48px;
      height: 48px;
    }

    .controls button.round.big {
      width: 64px;
      height: 64px;
    }
  }

  .audio {
    width: 100%;
    margin-top: 8px;
    text-align: left;
  }

  .volume {
    gap: 2px;
  }

  .row-label {
    display: flex;
    justify-content: space-between;
    font-size: 0.875rem;
  }

  .volume input {
    width: 100%;
  }

  .audio p {
    margin: 2px 0 0;
  }

  .side {
    grid-area: side;
    display: flex;
    flex-direction: column;
    align-self: start;
    min-width: 0;
    margin-top: 26px;
    padding: 20px;
    border-radius: 18px;
  }

  .side h2 {
    margin: 0 0 22px;
    color: var(--accent);
    font-size: 0.9rem;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }

  .queue-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .queue-list li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 10px 12px;
    border: 1px solid var(--edge);
    border-radius: 14px;
    background: rgb(255 255 255 / 0.02);
  }

  .requester {
    color: var(--accent);
  }





  .label {
    display: block;
    color: var(--accent);
    font-size: 0.8rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.3em;
  }

  .coming {
    margin-top: 16px;
  }

  .next-row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 0;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .cancel {
    flex: none;
    min-height: 36px;
    padding: 0 12px;
    font-size: 0.875rem;
  }

  .host-link {
    margin-top: 22px;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .host-link button {
    min-height: 32px;
    padding: 0 4px;
    background: transparent;
    color: var(--muted);
    text-decoration: underline;
  }

  /* Wide screens: three columns, the playlist name over the right one,
     and the page reaches the bottom of the window so the lyrics can too. */
  @media (min-width: 1280px) {
    .playing-page {
      display: flex;
      flex-direction: column;
      min-height: calc(100dvh - 40px - env(safe-area-inset-bottom));
    }

    .top {
      position: absolute;
      top: 0;
      right: 0;
      z-index: 2;
      justify-content: flex-end;
      gap: 12px;
    }

    .stage {
      flex: 1;
      grid-template-columns: 330px minmax(0, 1fr) 340px;
      grid-template-rows: auto 1fr;
      grid-template-areas:
        'art info side'
        'ctl info side';
      margin-top: 0;
    }

    .side {
      max-height: calc(100dvh - 120px - env(safe-area-inset-bottom));
      margin-top: 52px;
      overflow: hidden;
    }

    .side.clipped {
      mask-image: linear-gradient(#000 calc(100% - 90px), transparent);
    }
  }

  @media (max-width: 1279px) {
    .side {
      padding-top: 12px;
    }
  }

  @media (max-width: 600px) {
    .stage {
      margin-top: 16px;
    }

    .stage {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto;
      grid-template-areas:
        'art'
        'info'
        'ctl'
        'side';
    }

    .art {
      align-items: center;
      padding-top: 10px;
    }

    .pills {
      justify-content: center;
    }


    .song-info {
      width: 100%;
      text-align: center;
    }

    .badge {
      align-self: center;
    }

    .play-here {
      text-align: center;
    }

    .controls {
      justify-content: center;
      gap: 14px;
    }

    .label {
      display: flex;
      align-items: center;
      gap: 12px;
      margin-top: 18px;
    }

    .label::before,
    .label::after {
      content: '';
      flex: 1;
      height: 1px;
      background: linear-gradient(90deg, transparent, var(--accent));
    }

    .label::after {
      background: linear-gradient(90deg, var(--accent), transparent);
    }

    /* The record behind the cover reaches past it, so leave room around it. */
    .cover,
    .lyrics-button {
      width: min(54vw, 280px);
    }

    .cover {
      margin: 6% 0;
    }

    .lyrics-button {
      margin-top: 16px;
    }

    .wave {
      width: 40px;
    }

    .lyrics-button {
      position: relative;
      z-index: 2;
    }

    .disc {
      inset: -10%;
    }

    .wave {
      display: block;
    }

    .idle {
      align-items: center;
    }
  }
</style>
