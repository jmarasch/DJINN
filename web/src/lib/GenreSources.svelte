<script lang="ts">
  // Admin > Library: where album info comes from. Albums are asked of the
  // sources in the order listed until one has them (for genres, one with a
  // genre in the list), each can be switched off, and the ones that need a
  // key or contact take it on their own row. MusicBrainz's tick box is its
  // one switch (covers, years and artist matches too).
  import { onDestroy, onMount } from 'svelte'
  import { api } from './api'
  import SecretInput from './SecretInput.svelte'
  import GenreNameList from './GenreNameList.svelte'
  import { GENRE_LIST_ID } from './genreNames.svelte'
  import { toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import type { GenreSource, GenreSources, GenreWords, SourceCount, WordAlbum } from './types'

  let { changed }: { changed?: () => void } = $props()
  let info = $state<GenreSources | null>(null)
  let token = $state('')
  let contact = $state('')
  let spotifyId = $state('')
  let spotifySecret = $state('')
  let spotifySaved = $state<{ client_id: string | null; has_secret: boolean } | null>(null)
  let busy = $state(false)
  /** The admin's own words for genres the list lacks, loaded when opened. */
  let words = $state<GenreWords | null>(null)
  /** What's typed for each unused word. */
  let picks = $state<Record<string, string>>({})
  let wordsOpen = $state(false)
  let timer: ReturnType<typeof setInterval> | undefined

  const names: Record<GenreSource, string> = {
    discogs: 'Discogs',
    deezer: 'Deezer',
    apple: 'Apple',
    musicbrainz: 'MusicBrainz',
    spotify: 'Spotify',
  }

  async function load() {
    info = await api.genreSources().catch(() => null)
  }

  async function loadSpotify() {
    spotifySaved = await api.spotify().catch(() => null)
    spotifyId = spotifySaved?.client_id ?? ''
  }

  onMount(async () => {
    await load()
    contact = info?.musicbrainz_contact ?? ''
    void loadSpotify()
    // Progress while the lookups run.
    timer = setInterval(() => {
      if (info?.running) void load()
    }, 3000)
  })
  onDestroy(() => clearInterval(timer))

  async function saveOrder(list: GenreSources['sources']) {
    busy = true
    try {
      await api.saveGenreSources({ sources: list.map((s) => ({ source: s.source, on: s.on })) })
      await load()
      changed?.()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  function move(i: number, by: number) {
    if (!info) return
    const list = [...info.sources]
    const j = i + by
    if (j < 0 || j >= list.length) return
    ;[list[i], list[j]] = [list[j], list[i]]
    void saveOrder(list)
  }

  function toggle(i: number) {
    if (!info) return
    const list = info.sources.map((s, k) => (k === i ? { ...s, on: !s.on } : s))
    void saveOrder(list)
  }

  /** Saves one change and says so; `after` runs when it worked. */
  async function saving(work: () => Promise<unknown>, done: string, after?: () => void) {
    busy = true
    try {
      await work()
      toast(done)
      after?.()
      await load()
      changed?.()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  const setOn = (on: boolean) => saving(() => api.saveGenreSources({ on }), on ? t('gsrc.on_now') : t('gsrc.off_now'))
  const saveContact = () => saving(() => api.saveGenreSources({ musicbrainz_contact: contact.trim() }), t('common.saved'))
  const saveSpotify = (remove = false) =>
    saving(
      () => api.setSpotify(remove ? '' : spotifyId, remove ? '' : spotifySecret),
      remove ? t('libx.spotify_removed') : t('libx.spotify_ok'),
      () => {
        spotifySecret = ''
        void loadSpotify()
      },
    )

  async function saveToken(remove = false) {
    busy = true
    try {
      await api.saveGenreSources({ discogs_token: remove ? '' : token.trim() })
      token = ''
      toast(remove ? t('gsrc.token_removed') : t('gsrc.token_saved'))
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  async function lookNow() {
    await api.genreLookupNow().catch(() => {})
    toast(t('gsrc.started'))
    setTimeout(() => void load(), 1000)
  }

  async function loadWords() {
    words = await api.genreWords().catch(() => null)
  }

  /** Names `word` as a genre on the list (any name the list knows, so
   * "rap" files it under Hip hop), leaves it out (""), or forgets it (null). */
  async function setWord(word: string, genre: string | null) {
    busy = true
    try {
      await api.setGenreWord(word, genre)
      delete picks[word]
      await loadWords()
      const named = words?.words[word] || genre
      toast(genre === null ? t('gsrc.word_forgotten') : genre ? t('gsrc.word_named', { word, genre: named ?? genre }) : t('gsrc.word_left_out', { word }))
      await load()
      changed?.()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    } finally {
      busy = false
    }
  }

  /** The albums behind each word, once its list is opened. */
  let shown = $state<Record<string, WordAlbum[] | null>>({})

  async function toggleAlbums(word: string) {
    if (word in shown) {
      delete shown[word]
      return
    }
    shown[word] = null
    try {
      shown[word] = await api.genreWordAlbums(word)
    } catch (e) {
      delete shown[word]
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    }
  }

  const albumLink = (id: number) => `${location.pathname}#/album/${id}`

  // The words load the first time their section opens.
  $effect(() => {
    if (wordsOpen && !words) void loadWords()
  })

  function openWords() {
    wordsOpen = true
    setTimeout(() => document.getElementById('gsrc-words')?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }), 50)
  }

  const fmt = (n: number) => n.toLocaleString(locale.code)
</script>

<section class="card" data-advanced>
  <h3>{t('gsrc.title')}</h3>
  <p class="small muted">{t('gsrc.note')}</p>
  {#if info}
    <label class="switch big">
      <input type="checkbox" checked={info.on} disabled={busy} onchange={(e) => setOn(e.currentTarget.checked)} />
      <b>{t('gsrc.switch')}</b>
    </label>
    <ol class="sources">
      {#each info.sources as s, i (s.source)}
        <li class:off={!s.on}>
          <div class="head">
            <label class="check">
              <input type="checkbox" checked={s.on} disabled={busy} onchange={() => toggle(i)} />
              <span>{names[s.source]}</span>
            </label>
            {#if s.on && s.missing}<span class="small muted">{t(`gsrc.missing_${s.source}`)}</span>{/if}
            <span class="moves">
              <button type="button" class="icon" disabled={busy || i === 0} aria-label={t('gsrc.up', { name: names[s.source] })} onclick={() => move(i, -1)}>&uarr;</button>
              <button type="button" class="icon" disabled={busy || i === info.sources.length - 1} aria-label={t('gsrc.down', { name: names[s.source] })} onclick={() => move(i, 1)}>&darr;</button>
            </span>
          </div>
          {#if s.on && s.source === 'discogs'}
            <form class="inline keys" onsubmit={(e) => { e.preventDefault(); void saveToken() }}>
              <label>
                {t('gsrc.token')}
                <SecretInput bind:value={token} label={t('gsrc.token')} placeholder={info.has_discogs_token ? t('libx.secret_saved') : t('gsrc.token_hint')} />
              </label>
              <button disabled={busy || !token.trim()}>{t('common.save')}</button>
              {#if info.has_discogs_token}<button type="button" disabled={busy} onclick={() => saveToken(true)}>{t('common.remove')}</button>{/if}
            </form>
            <p class="small muted keys">
              {t('gsrc.token_how')}
              <a href="https://www.discogs.com/settings/developers" target="_blank" rel="noopener noreferrer">discogs.com/settings/developers</a>
            </p>
          {:else if s.on && s.source === 'musicbrainz'}
            <form class="inline keys" onsubmit={(e) => { e.preventDefault(); void saveContact() }}>
              <label>
                {t('libx.contact')}
                <input type="text" bind:value={contact} placeholder="you@example.com" maxlength="200" autocapitalize="none" />
              </label>
              <button disabled={busy || contact.trim() === (info.musicbrainz_contact ?? '').trim()}>{t('common.save')}</button>
            </form>
            <p class="small muted keys">{t('gsrc.mb_note')}</p>
          {:else if s.on && s.source === 'spotify'}
            <form class="inline keys" onsubmit={(e) => { e.preventDefault(); void saveSpotify() }}>
              <label>
                {t('libx.client_id')}
                <input bind:value={spotifyId} autocomplete="off" spellcheck="false" maxlength="64" placeholder={t('libx.client_id_hint')} />
              </label>
              <label>
                {t('libx.client_secret')}
                <SecretInput bind:value={spotifySecret} label={t('libx.spotify_secret')} placeholder={spotifySaved?.has_secret ? t('libx.secret_saved') : t('libx.secret_hint')} />
              </label>
              <button disabled={busy || !spotifyId.trim() || (!spotifySecret.trim() && !spotifySaved?.has_secret)}>{t('common.save')}</button>
              {#if spotifySaved?.client_id}<button type="button" disabled={busy} onclick={() => saveSpotify(true)}>{t('common.remove')}</button>{/if}
            </form>
            <p class="small muted keys">
              {t('libx.spotify_how_at')}
              <a href="https://developer.spotify.com/dashboard" target="_blank" rel="noopener noreferrer">developer.spotify.com/dashboard</a>,
              {t('libx.spotify_how_1')} <code>http://127.0.0.1:8066/</code> {t('libx.spotify_how_2')}
            </p>
          {/if}
        </li>
      {/each}
    </ol>

    {#snippet counts(rows: SourceCount[], asking: GenreSource | null)}
      <div class="counts small">
        {#each rows as c (c.source)}
          <b>{names[c.source]}</b>
          <span>{t('gsrc.row', { asked: fmt(c.asked), found: fmt(c.found) })}{#if c.known}{t('gsrc.row_known', { known: fmt(c.known) })}{/if}</span>
          <span class="muted">
            {#if c.stopped}{t('gsrc.stopped', { why: c.stopped })}{:else if c.source === asking}{t('gsrc.asking_now')}{/if}
          </span>
        {/each}
      </div>
    {/snippet}
    {#if info.running && info.progress.total}
      {@render counts(info.progress.by_source, info.progress.source)}
      <p class="small muted">{t('gsrc.checking', { done: fmt(info.progress.done), total: fmt(info.progress.total) })}</p>
    {:else}
      {#if info.last}
        {@const last = info.last}
        <p class="small muted">{t('gsrc.last_run')}</p>
        {#if last.by_source?.length}{@render counts(last.by_source, null)}{/if}
        {#each last.unavailable.filter(([s]) => !last.by_source?.some((c) => c.source === s)) as [source, why] (source)}
          <p class="small muted">{names[source]}: {why}</p>
        {/each}
      {/if}
      <button type="button" disabled={!info.on || !info.sources.some((x) => x.on && !x.missing)} onclick={lookNow}>{t('gsrc.look_now')}</button>
    {/if}

    {@const tot = info.totals}
    <div class="library small">
      <b>{t('gsrc.library', { n: tot.albums })}</b>
      <span>{t('gsrc.with_genre', { n: fmt(tot.with_genre) })}</span>
      <span>{t('gsrc.not_found', { n: fmt(tot.not_found) })}</span>
      {#if tot.unlisted}
        <button type="button" class="link" onclick={openWords}>{t('gsrc.unlisted', { n: fmt(tot.unlisted) })}</button>
      {/if}
      {#if tot.waiting}<span>{t('gsrc.waiting', { n: fmt(tot.waiting) })}</span>{/if}
    </div>

    <details id="gsrc-words" bind:open={wordsOpen}>
      <summary class="small">{t('gsrc.unknown', { n: info.unknown.length })}</summary>
      <p class="small muted">{t('gsrc.unknown_note')}</p>
      {#if words}
        <GenreNameList />
        {#if info.unknown.length}
          <div class="words">
            {#each info.unknown as { word, albums: n, by_hand } (word)}
              <button
                type="button"
                class="link small word"
                aria-expanded={word in shown}
                title={t('gsrc.see_albums')}
                onclick={() => toggleAlbums(word)}
              >{word} <span class="muted">({fmt(n)})</span>{#if by_hand}<span class="hand">{t('gsrc.by_hand')}</span>{/if}</button>
              <form class="inline" onsubmit={(e) => { e.preventDefault(); void setWord(word, picks[word] ?? '') }}>
                <input
                  type="text"
                  list={GENRE_LIST_ID}
                  placeholder={t('gsrc.pick_genre')}
                  aria-label={t('gsrc.genre_for', { word })}
                  value={picks[word] ?? ''}
                  oninput={(e) => (picks[word] = e.currentTarget.value)}
                />
                <button disabled={busy || !(picks[word] ?? '').trim()}>{t('gsrc.use')}</button>
                <button type="button" disabled={busy} onclick={() => setWord(word, '')}>{t('gsrc.leave_out')}</button>
              </form>
              {#if word in shown}
                <div class="albums small">
                  {#if shown[word] === null}
                    <span class="muted">{t('common.loading')}</span>
                  {:else if !shown[word]?.length}
                    <span class="muted">{t('gsrc.no_albums')}</span>
                  {:else}
                    <p class="muted">{t('gsrc.albums_note')}</p>
                    <ul>
                      {#each shown[word] ?? [] as a (a.id)}
                        <li>
                          <a href={albumLink(a.id)} target="_blank" rel="noopener">{a.artist} &middot; {a.title}</a>
                          <span class="muted">{a.sources.map((x) => (x === 'hand' ? t('gsrc.by_hand') : (names[x as GenreSource] ?? x))).join(', ')}: {a.genres}</span>
                        </li>
                      {/each}
                    </ul>
                  {/if}
                </div>
              {/if}
            {/each}
          </div>
        {/if}
        {#if Object.keys(words.words).length}
          <p class="small muted">{t('gsrc.your_words')}</p>
          <div class="words">
            {#each Object.entries(words.words) as [word, genre] (word)}
              <span class="small">{word} &rarr; {genre || t('gsrc.left_out')}</span>
              <button type="button" class="small-button" disabled={busy} onclick={() => setWord(word, null)}>{t('common.remove')}</button>
            {/each}
          </div>
        {/if}
      {/if}
    </details>
  {/if}
</section>

<style>
  .sources {
    list-style: none;
    padding: 0;
    margin: 0.5rem 0 1rem;
    display: grid;
    gap: 0.35rem;
  }
  .sources li {
    padding: 0.35rem 0.6rem;
    border: 1px solid var(--edge);
    border-radius: 8px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }
  .sources li.off .head span:not(.moves) {
    opacity: 0.55;
  }
  .keys {
    margin: 0.4rem 0 0.2rem;
  }
  .counts {
    display: grid;
    grid-template-columns: auto auto 1fr;
    gap: 0.2rem 1.2rem;
    margin: 0.5rem 0 0.25rem;
  }
  .library {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    margin: 0.75rem 0 0.25rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--line);
  }
  .library .link {
    padding: 0;
    background: none;
    border: none;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
    font: inherit;
  }
  .words {
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: center;
    gap: 0.35rem 1rem;
    margin: 0.4rem 0 0.6rem;
  }
  .words > button {
    justify-self: start;
  }
  .words .word {
    text-align: left;
  }
  .hand {
    margin-left: 0.4rem;
    padding: 0 0.35rem;
    border: 1px solid var(--edge-strong);
    border-radius: 6px;
    font-size: 0.75rem;
  }
  .albums {
    grid-column: 1 / -1;
    padding: 0.4rem 0.7rem;
    border: 1px solid var(--edge);
    border-radius: 8px;
  }
  .albums p {
    margin: 0 0 0.3rem;
  }
  .albums ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.25rem;
  }
  .albums li {
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem 0.8rem;
  }
  .words form {
    display: flex;
    gap: 0.35rem;
    flex-wrap: wrap;
  }
  .words input {
    flex: 1;
    min-width: 10rem;
  }
  /* app.css flattens buttons in list rows; these are real buttons. */
  .sources .keys button {
    padding: 0 16px;
    background: var(--surface-2);
  }
  .moves {
    margin-left: auto;
    display: flex;
    gap: 0.25rem;
  }
  .sources .check {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 0.5rem;
    margin: 0;
  }
  .sources .check input {
    width: auto;
    margin: 0;
  }
</style>
