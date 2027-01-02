<script lang="ts">
  // One party mode: what it leans into and bans, beside a preview of what it
  // would play. Everything is saved as it's changed, and counts at once if
  // the mode is on.
  import { api } from './api'
  import Art from './Art.svelte'
  import GenreKinds from './GenreKinds.svelte'
  import Icon from './Icon.svelte'
  import Sheet from './Sheet.svelte'
  import { app, toast } from './state.svelte'
  import { t } from './i18n.svelte'
  import type { ModeFound, ModeKind, ModePreview, ModePreviewSong, ModeRule, NamedModeRule, PartyStyle } from './types'

  let { id, onclose }: { id: number; onclose: () => void } = $props()

  let mode = $state<PartyStyle | null>(null)
  let rules = $state<NamedModeRule[]>([])
  let preview = $state<ModePreview | null>(null)
  let count = $state(50)
  let drawing = $state(false)

  let query = $state('')
  let found = $state<ModeFound | null>(null)
  /** The genre whose kinds are being chosen, and for which side. */
  let genre = $state<{ name: string; lean: boolean } | null>(null)
  /** The preview song whose menu is open. */
  let song = $state<ModePreviewSong | null>(null)

  const leans = $derived(rules.filter((r) => r.lean))
  const bans = $derived(rules.filter((r) => !r.lean))
  const on = $derived(app.partyMode?.id === id)

  $effect(() => {
    open().catch((e) => toast(e.message, true))
  })

  async function open() {
    const detail = await api.partyMode(id)
    mode = detail.mode
    rules = detail.rules
    count = detail.preview
    await draw(false)
  }

  let latest = 0
  /** Draws the preview: with `keep`, songs still allowed stay where they are. */
  async function draw(keep: boolean) {
    const ask = ++latest
    drawing = true
    try {
      const songs = keep && preview ? preview.songs.map((s) => s.id) : []
      const shown = await api.previewPartyMode(id, count, songs)
      if (ask !== latest) return
      preview = shown
      count = shown.count
    } catch (e) {
      if (ask === latest) toast(e instanceof Error ? e.message : t('common.load_failed'), true)
    } finally {
      if (ask === latest) drawing = false
    }
  }

  async function change(add: ModeRule[], remove: ModeRule[] = []) {
    // A lean changes the whole mix; a ban only takes songs out of it.
    const leaning = [...add, ...remove].some((r) => r.lean) || remove.length > 0
    try {
      rules = await api.changeModeRules(id, add, remove)
      await draw(!leaning)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }

  function put(kind: ModeKind, ref: string | number, lean: boolean) {
    song = null
    if (kind === 'genre') genre = { name: String(ref), lean }
    else void change([{ kind, ref: String(ref), lean }])
  }

  let findTimer: ReturnType<typeof setTimeout>
  $effect(() => {
    const q = query.trim()
    clearTimeout(findTimer)
    if (!q) {
      found = null
      return
    }
    findTimer = setTimeout(async () => {
      try {
        const answer = await api.findForMode(q)
        if (q === query.trim()) found = answer
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.load_failed'), true)
      }
    }, 250)
    return () => clearTimeout(findTimer)
  })

  const nothingFound = $derived(found && !found.genres.length && !found.artists.length && !found.tracks.length)
  const sideOf = (kind: ModeKind, ref: string | number) =>
    rules.find((r) => r.kind === kind && r.ref.toLowerCase() === String(ref).toLowerCase())

  let shareTimer: ReturnType<typeof setTimeout>
  function saveShare() {
    clearTimeout(shareTimer)
    shareTimer = setTimeout(async () => {
      if (!mode) return
      try {
        await api.setModeLean(id, mode.lean_share)
        await draw(false)
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
      }
    }, 300)
  }

  async function toggle() {
    if (!mode) return
    const wasOn = on
    try {
      if (wasOn) await api.stopPartyMode()
      else await api.startPartyMode(id)
      toast(t(wasOn ? 'pm.stopped' : 'pm.started', { name: mode.name }))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    }
  }
</script>

{#snippet pick(kind: ModeKind, ref: string | number, name: string, note: string)}
  {@const side = sideOf(kind, ref)}
  <div class="pick">
    <span class="grow">
      <span class="ellipsis">{name}</span>
      <span class="small muted ellipsis">{note}</span>
    </span>
    <button class="small-button" class:lean={side?.lean} aria-pressed={!!side?.lean} onclick={() => put(kind, ref, true)}>
      {t('pm.lean')}
    </button>
    <button class="small-button" class:ban={side && !side.lean} aria-pressed={!!side && !side.lean} onclick={() => put(kind, ref, false)}>
      {t('pm.ban')}
    </button>
  </div>
{/snippet}

{#snippet chips(list: NamedModeRule[], none: string)}
  <div class="rules">
    {#each list as rule (`${rule.kind}:${rule.ref}`)}
      <span class="rule" class:ban={!rule.lean} class:lean={rule.lean}>
        {#if rule.kind === 'genre'}
          <button class="name" title={t('pm.kinds_edit')} onclick={() => (genre = { name: rule.name, lean: rule.lean })}>{rule.name}</button>
        {:else}
          <span class="name">
            {rule.name}{#if rule.artist}<span class="muted"> · {rule.artist}</span>{/if}
          </span>
        {/if}
        <span class="kind">{t(`pm.kind_${rule.kind}`)}</span>
        <button class="off" aria-label={t('pm.take_off', { name: rule.name })} onclick={() => change([], [rule])}>×</button>
      </span>
    {:else}
      <p class="small muted">{none}</p>
    {/each}
  </div>
{/snippet}

{#if mode}
  <div class="head">
    <button class="icon-only" aria-label={t('pm.back')} onclick={onclose}><Icon name="back" /></button>
    <h2 class="ellipsis">{mode.name}</h2>
    <button class:primary={!on} onclick={toggle}>{on ? t('pm.stop') : t('pm.start')}</button>
  </div>
  <div class="columns">
    <div>
      <section class="card">
        <h3>{t('pm.add')}</h3>
        <input type="search" placeholder={t('pm.find')} bind:value={query} autocomplete="off" />
        {#if found}
          {#if nothingFound}<p class="small muted">{t('search.no_matches', { query: query.trim() })}</p>{/if}
          {#if found.genres.length}
            <h4>{t('sp.genres')}</h4>
            {#each found.genres as g (g.name)}{@render pick('genre', g.name, g.name, t('count.songs', { n: g.songs }))}{/each}
          {/if}
          {#if found.artists.length}
            <h4>{t('sp.artists')}</h4>
            {#each found.artists as a (a.id)}{@render pick('artist', a.id, a.name, '')}{/each}
          {/if}
          {#if found.tracks.length}
            <h4>{t('sp.songs')}</h4>
            {#each found.tracks as s (s.id)}{@render pick('track', s.id, s.title, s.artist ?? '')}{/each}
          {/if}
        {/if}
      </section>

      <section class="card">
        <h3>{t('pm.leaning')}</h3>
        {@render chips(leans, t('pm.leaning_none'))}
        {#if leans.length}
          <label class="slider">
            <span class="row-label">{t('pm.share')} <span class="muted">{mode.lean_share}%</span></span>
            <input type="range" min="0" max="100" step="5" bind:value={mode.lean_share} oninput={saveShare} />
          </label>
          <p class="small muted">{mode.lean_share === 100 ? t('pm.share_all') : t('pm.share_note')}</p>
        {/if}
      </section>

      <section class="card">
        <h3>{t('pm.banned')}</h3>
        {@render chips(bans, t('pm.banned_none'))}
        <p class="small muted">{t('pm.banned_note')}</p>
      </section>
    </div>

    <section class="card">
      <div class="preview-head">
        <h3>{t('pm.preview')}</h3>
        <label class="small">
          {t('pm.count')}
          <input type="number" min="10" max="1000" step="10" bind:value={count} onchange={() => draw(true)} />
        </label>
        <button class="small-button" disabled={drawing} onclick={() => draw(false)}>
          <Icon name="shuffle" size={16} /> {t('pm.again')}
        </button>
      </div>
      {#if preview}
        <p class="small muted">
          {t('pm.totals', { library: preview.library, banned: preview.banned, leaned: preview.leaned })}
        </p>
        <div class="songs" class:drawing>
          {#each preview.songs as s (s.id)}
            <div class="song">
              <Art hash={s.art_hash} size={40} />
              <span class="grow">
                <span class="ellipsis">{s.title}</span>
                <span class="small muted ellipsis">
                  {#if s.leaned}<span class="mark" title={t('pm.leaned_in')}>●</span>{/if}
                  {[s.artist, s.genres.join(', ')].filter(Boolean).join(' · ')}
                </span>
              </span>
              <button class="icon-only" aria-label={t('pm.song_menu', { title: s.title })} onclick={() => (song = s)}>
                <Icon name="more" size={20} />
              </button>
            </div>
          {:else}
            <p class="small muted">{t('pm.preview_none')}</p>
          {/each}
        </div>
      {/if}
    </section>
  </div>
{/if}

{#if song}
  {@const s = song}
  <Sheet title={s.title} onclose={() => (song = null)}>
    <button class="menu-item" onclick={() => put('track', s.id, false)}>{t('pm.ban_song')}</button>
    {#each s.credits as artist (artist.id)}
      <button class="menu-item" onclick={() => put('artist', artist.id, false)}>{t('pm.ban_artist', { name: artist.name })}</button>
    {/each}
    {#each s.genres as name (name)}
      <button class="menu-item" onclick={() => put('genre', name, false)}>{t('pm.ban_genre', { name })}</button>
    {/each}
    {#each s.credits as artist (artist.id)}
      <button class="menu-item" onclick={() => put('artist', artist.id, true)}>{t('pm.lean_artist', { name: artist.name })}</button>
    {/each}
    {#each s.genres as name (name)}
      <button class="menu-item" onclick={() => put('genre', name, true)}>{t('pm.lean_genre', { name })}</button>
    {/each}
  </Sheet>
{/if}

{#if genre}
  <GenreKinds
    name={genre.name}
    lean={genre.lean}
    {rules}
    onclose={() => (genre = null)}
    onsave={(add, remove) => {
      genre = null
      void change(add, remove)
    }}
  />
{/if}

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
  }

  .head h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
  }

  .columns {
    display: grid;
    gap: 12px;
    align-items: start;
  }

  .columns > * {
    min-width: 0;
  }

  @media (min-width: 1100px) {
    .columns {
      grid-template-columns: minmax(320px, 2fr) 3fr;
    }

    .songs {
      max-height: calc(100dvh - 300px);
      min-height: 320px;
      overflow-y: auto;
    }
  }

  h3 {
    margin: 0;
  }

  h4 {
    margin: 10px 0 2px;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .pick,
  .song {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 0;
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  .grow > .ellipsis {
    display: block;
  }

  .small-button.lean {
    background: var(--accent);
    color: var(--accent-text);
  }

  .small-button.ban {
    background: var(--bad);
    color: #fff;
  }

  .rules {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 260px;
    overflow-y: auto;
  }

  .rules p {
    margin: 0;
  }

  .rule {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 2px 4px 2px 12px;
    border: 1px solid var(--accent);
    border-radius: 999px;
    background: var(--surface-2);
    font-size: 0.875rem;
  }

  .rule.ban {
    border-color: var(--bad);
  }

  .rule .name {
    min-width: 0;
    min-height: 0;
    padding: 0;
    overflow: hidden;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .rule button.name {
    text-decoration: underline;
    text-decoration-color: var(--muted);
    text-underline-offset: 3px;
  }

  .kind {
    color: var(--muted);
    font-size: 0.6875rem;
  }

  .off {
    flex: none;
    width: 32px;
    min-height: 32px;
    padding: 0;
    background: transparent;
    color: var(--muted);
  }

  .slider {
    gap: 2px;
  }

  .row-label {
    display: flex;
    justify-content: space-between;
    font-size: 0.875rem;
  }

  .preview-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }

  .preview-head h3 {
    flex: 1;
  }

  .preview-head label {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }

  .preview-head input {
    width: 84px;
  }

  .songs.drawing {
    opacity: 0.6;
  }

  .mark {
    color: var(--accent);
    font-size: 0.625rem;
  }

  .menu-item {
    display: block;
    width: 100%;
    background: transparent;
    color: var(--text);
    text-align: left;
  }
</style>
