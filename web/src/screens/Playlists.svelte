<script lang="ts">
  import { t } from '../lib/i18n.svelte'
  import { onMount } from 'svelte'
  import { api } from '../lib/api'
  import Icon from '../lib/Icon.svelte'
  import ImportPlaylist from '../lib/ImportPlaylist.svelte'
  import { app, canStartAutoMix, isAdmin, playingFrom, toast } from '../lib/state.svelte'
  import { EVERYDAY, type BuiltInListItem, type PartyStyle, type PlaylistListItem } from '../lib/types'

  let playlists = $state<PlaylistListItem[]>([])
  let builtIn = $state<BuiltInListItem[]>([])
  let modes = $state<PartyStyle[]>([])
  let name = $state('')

  async function load() {
    ;[playlists, builtIn, modes] = await Promise.all([
      api.playlists(),
      api.builtInLists(),
      isAdmin() ? api.smartPlay().then((smart) => smart.styles.filter((m) => m.id !== EVERYDAY)) : [],
    ])
  }

  onMount(() => {
    load().catch((e) => toast(e.message, true))
  })

  // Reload when the playing playlist changes.
  $effect(() => {
    void app.player.playlist?.id
    void app.partyMode
    load().catch(() => {})
  })

  async function create(e: SubmitEvent) {
    e.preventDefault()
    try {
      const playlist = await api.createPlaylist(name)
      name = ''
      location.hash = `/playlist/${playlist.id}`
    } catch (err) {
      toast(err instanceof Error ? err.message : t('pls.create_failed'), true)
    }
  }

  async function stop() {
    await api.stopPlaylist().catch((e) => toast(e.message, true))
  }

  async function playWild() {
    if (wild) {
      toast(t('pls.wild_on'))
      return
    }
    try {
      await api.playWild()
      toast(t('pls.wild_started'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('pls.wild_failed'), true)
    }
  }

  async function switchMode(mode: PartyStyle) {
    const on = app.partyMode?.id === mode.id
    try {
      if (on) await api.stopPartyMode()
      else await api.startPartyMode(mode.id)
      toast(t(on ? 'pm.stopped' : 'pm.started', { name: mode.name }))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    }
  }

  /** Wild play has no playlist of its own: its id is -1. */
  const wild = $derived(app.player.playlist?.id === -1 && !app.partyMode)
</script>

<h1>{t('nav.playlists')}</h1>
<p class="muted small">
  {t('pls.intro_1')} <Icon name="playlist" size={14} /> {t('pls.intro_2')}
  {#if canStartAutoMix()}The playing playlist fills in whenever nobody has requested anything.{/if}
</p>

<a class="favorites card" href="#/favorites">
  <Icon name="heart" />
  <span class="grow">{t('pls.favorites')}</span>
  <span class="small muted">{t('pls.favorites_note')}</span>
</a>

{#if app.player.playlist}
  <div class="playing card">
    <span>{t('pls.playing_from')} <b>{playingFrom(app.player.playlist)}</b></span>
    {#if canStartAutoMix()}<button onclick={stop}>{t('pls.stop')}</button>{/if}
  </div>
{/if}

{#if isAdmin() && !(app.partyMode && app.player.playlist?.id === -1)}
<button class="row wild" class:active={wild} onclick={playWild}>
  <span class="icon"><Icon name="shuffle" /></span>
  <span class="text">
    <span class="ellipsis block">{t('pls.wild')}</span>
    <span class="muted small">{t('pls.wild_note')}</span>
  </span>
  {#if wild}
    <span class="badge">{t('pls.playing')}</span>
  {:else}
    <span class="play">{t('pls.play')}</span>
  {/if}
</button>
{/if}

{#each builtIn as item (item.list)}
  <a class="row" href="#/playlists/{item.list}">
    <span class="icon"><Icon name={item.list === 'recently_added' ? 'clock' : 'disc'} /></span>
    <span class="text">
      <span class="ellipsis block">{t(`pls.${item.list}`)}</span>
      <span class="muted small">{t('count.songs', { n: item.songs })} · {t(`pls.${item.list}_note`)}</span>
    </span>
    {#if item.active}<span class="badge">{t('pls.playing')}</span>{/if}
  </a>
{/each}

{#if modes.length}
  <h2>{t('pm.title')}</h2>
  <p class="muted small">{t('pm.short')}</p>
  {#each modes as mode (mode.id)}
    <div class="row">
      <span class="icon"><Icon name="headphones" /></span>
      <span class="text">
        <span class="ellipsis block">{mode.name}</span>
        <span class="muted small">{t('pm.leans', { n: mode.leans })} · {t('pm.bans', { n: mode.bans })}</span>
      </span>
      {#if app.partyMode?.id === mode.id}<span class="badge">{t('pm.on')}</span>{/if}
      <button class="small-button" class:primary={app.partyMode?.id !== mode.id} onclick={() => switchMode(mode)}>{t(app.partyMode?.id === mode.id ? 'pm.stop' : 'pm.start')}</button>
    </div>
  {/each}
  <h2>{t('nav.playlists')}</h2>
{/if}

<form class="new" onsubmit={create}>
  <input placeholder={t('pls.new')} bind:value={name} maxlength="60" />
  <button class="primary" disabled={!name.trim()}>{t('pls.create')}</button>
</form>
<ImportPlaylist onimported={() => load().catch(() => {})} />

{#each playlists as playlist (playlist.id)}
  <a class="row" href="#/playlist/{playlist.id}">
    <span class="icon"><Icon name="playlist" /></span>
    <span class="text">
      <span class="ellipsis block">{playlist.name}</span>
      <span class="muted small">
        {t('pls.items', { n: playlist.entry_count })} ·
        {playlist.shuffle ? t('pls.shuffle') : t('pls.in_order')}
        {#if playlist.owner_id !== app.me?.id}{t('pl.from', { owner: playlist.owner })}{:else if playlist.shared}{t('pls.shared')}{/if}
        {#if playlist.problem_songs}
          · <span class="flag"><Icon name="warning" size={13} /> {t('pls.cant_play', { n: playlist.problem_songs })}</span>
        {/if}
      </span>
    </span>
    {#if playlist.active}<span class="badge">{t('pls.playing')}</span>{/if}
  </a>
{:else}
  <p class="muted">{t('pls.none')}</p>
{/each}

<style>
  .favorites {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    color: inherit;
    text-decoration: none;
  }

  .favorites :global(svg) {
    color: var(--accent);
  }

  .favorites .grow {
    flex: 1;
    font-weight: 600;
  }

  .wild {
    width: 100%;
    margin-bottom: 12px;
    padding: 0;
    border-radius: 0;
    background: transparent;
    text-align: left;
    font: inherit;
  }

  .wild .play {
    flex: none;
    display: grid;
    place-items: center;
    min-height: 36px;
    padding: 0 16px;
    border-radius: 10px;
    background: var(--accent);
    color: var(--accent-text);
    font-weight: 600;
  }

  .playing {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
  }

  .new {
    display: flex;
    gap: 8px;
    margin: 12px 0;
  }

  .new input {
    flex: 1;
    min-width: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 64px;
    color: var(--text);
    text-decoration: none;
    border-bottom: 1px solid var(--line);
  }

  .icon {
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border-radius: 8px;
    background: var(--surface-2);
    color: var(--accent);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .block {
    display: block;
  }

  .flag {
    color: var(--bad);
    white-space: nowrap;
  }

  .badge {
    padding: 2px 8px;
    border-radius: 6px;
    background: var(--surface-2);
    color: var(--accent);
    font-size: 0.75rem;
  }
</style>
