<script lang="ts">
  // One row of Library Problems, opened: what's wrong up close and the ways
  // to put it right without leaving the list. The changes are the library
  // editor's own (tags, covers, renames, the trash), so they ask to unlock
  // like it does and files written can be undone.
  import { onMount } from 'svelte'
  import { api } from './api'
  import { cleanGenre, cleanTitle } from './cleanTitle'
  import CoverWindow from './CoverWindow.svelte'
  import { GENRE_LIST_ID, settleGenres } from './genreNames.svelte'
  import GenreNameList from './GenreNameList.svelte'
  import { locale, t } from './i18n.svelte'
  import ProblemLyrics from './ProblemLyrics.svelte'
  import { unlocked } from './protected.svelte'
  import { toast } from './state.svelte'
  import type {
    EditorApplied,
    EditorChange,
    EditorCoreField,
    EditTarget,
    ProblemCover,
    ProblemItem,
    ProblemKind,
    ProblemLook,
    ProblemSong,
  } from './types'

  let {
    kind,
    item,
    onfixed,
  }: {
    kind: ProblemKind
    item: ProblemItem
    /** Something was put right; `batch` undoes it when files were written. */
    onfixed: (batch: number | null) => void
  } = $props()

  /** The tags each kind is about; one box per song, or one for all of them. */
  const PER_SONG: Partial<Record<ProblemKind, EditorCoreField[]>> = {
    tags: ['title', 'artist', 'album', 'track_no', 'year'],
    reported: ['title', 'artist', 'album'],
    no_artist: ['artist'],
    no_album: ['album', 'album_artist'],
    bogus_values: ['track_no', 'disc_no'],
    title_junk: ['title'],
    name_mismatch: ['title'],
    messy_genres: ['genre'],
    track_gaps: ['disc_no', 'track_no', 'title'],
  }
  const FOR_ALL: Partial<Record<ProblemKind, EditorCoreField>> = {
    album_no_year: 'year',
    album_no_genre: 'genre',
    split_across_artists: 'album_artist',
  }
  const COVERS: ProblemKind[] = ['cover_differs', 'album_no_cover']
  const LYRICS: ProblemKind[] = ['no_lyrics', 'junk_lyrics', 'ai_lyrics', 'reported_lyrics', 'wrong_lyrics', 'odd_lyrics']
  /** The file itself may be the trouble: replace it or throw it away. */
  const FILES: ProblemKind[] = [
    'wont_play',
    'reported',
    'odd_length',
    'low_bitrate',
    'bogus_values',
    'identical_files',
    'duplicates',
    'duplicate_albums',
    'name_mismatch',
  ]
  const TARGET_KEY = 'djinn.problems.target'

  // svelte-ignore state_referenced_locally
  const fields = PER_SONG[kind] ?? []
  // svelte-ignore state_referenced_locally
  const forAll = FOR_ALL[kind]
  // svelte-ignore state_referenced_locally
  const covers = COVERS.includes(kind)
  // svelte-ignore state_referenced_locally
  const files = FILES.includes(kind)

  let look = $state<ProblemLook | null>(null)
  let failed = $state('')
  let busy = $state(false)
  let target = $state<EditTarget>('database')
  /** What's typed, by song and field. */
  let typed = $state<Record<number, Partial<Record<EditorCoreField, string>>>>({})
  let all = $state('')
  let spelling = $state('')
  let playing = $state<number | null>(null)
  let coverWindow = $state(false)

  const songs = $derived(look?.songs ?? [])
  const canWrite = $derived(songs.length > 0 && songs.every((s) => s.editable))
  const names = $derived(kind === 'artist_variants' ? item.detail.split('  /  ') : [])
  const value = (song: ProblemSong, field: EditorCoreField) => {
    const v = kind === 'messy_genres' && field === 'genre' ? song.tag_genre : song[field]
    return v === null ? '' : String(v)
  }

  onMount(async () => {
    try {
      const found = await api.problemLook(kind, item, names)
      for (const song of found.songs) {
        const start: Partial<Record<EditorCoreField, string>> = {}
        for (const field of fields) start[field] = value(song, field)
        if (kind === 'title_junk') start.title = cleanTitle(song.title)
        if (kind === 'messy_genres') start.genre = cleanGenre(song.tag_genre ?? '')
        typed[song.id] = start
      }
      const kept = localStorage.getItem(TARGET_KEY)
      const may = found.songs.length > 0 && found.songs.every((s) => s.editable)
      target = may && kept !== 'database' ? 'library' : 'database'
      if (kind === 'split_across_artists') all = mostUsed(found.songs.map((s) => s.album_artist ?? s.artist ?? ''))
      if (names.length) {
        const written = found.songs.map((s) => names.find((name) => name === s.artist || name === s.album_artist) ?? '')
        spelling = mostUsed(written) || names[0]
      }
      look = found
    } catch (e) {
      failed = e instanceof Error ? e.message : t('prob.list_failed')
    }
  })

  function mostUsed(words: string[]): string {
    const counts = new Map<string, number>()
    for (const word of words.filter(Boolean)) counts.set(word, (counts.get(word) ?? 0) + 1)
    return [...counts].sort((a, b) => b[1] - a[1])[0]?.[0] ?? ''
  }

  function keepTarget() {
    localStorage.setItem(TARGET_KEY, target)
  }

  const n = (x: number) => x.toLocaleString(locale.code)
  const size = (bytes: number) => bytes < 1e6 ? t('pf.kb', { n: n(Math.round(bytes / 1e3)) }) : t('pf.mb', { n: (bytes / 1e6).toLocaleString(locale.code, { maximumFractionDigits: 1 }) })
  const length = (ms: number | null) =>
    ms === null ? '' : `${Math.floor(ms / 60000)}:${String(Math.round((ms % 60000) / 1000)).padStart(2, '0')}`
  const facts = (song: ProblemSong) =>
    [
      song.codec === 'mpeg' ? 'MP3' : song.codec?.toUpperCase(),
      song.duration_ms ? t('pf.kbps', { n: n(Math.round((song.size * 8) / song.duration_ms)) }) : '',
      length(song.duration_ms),
      size(song.size),
    ]
      .filter(Boolean)
      .join(' · ')

  async function run(what: () => Promise<number | null | undefined>, stay = false) {
    if (busy) return
    busy = true
    try {
      const batch = await unlocked(what)
      if (batch !== undefined && !stay) onfixed(batch)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    } finally {
      busy = false
    }
  }

  /** The batch, or an error naming the first song that failed. */
  function applied(done: EditorApplied): number | null {
    if (done.failed.length) throw new Error(done.failed[0].error)
    return done.batch
  }

  function tagChanges(): EditorChange[] {
    const out: EditorChange[] = []
    for (const song of songs) {
      if (forAll) {
        if (all.trim() && all.trim() !== value(song, forAll)) out.push({ id: song.id, field: forAll, value: all.trim() })
      } else if (names.length) {
        for (const field of ['artist', 'album_artist'] as const) {
          const now = song[field]
          const next = now === null ? null : respell(now)
          if (next !== now) out.push({ id: song.id, field, value: next })
        }
      } else {
        for (const field of fields) {
          const next = (typed[song.id]?.[field] ?? '').trim()
          if (next !== value(song, field)) out.push({ id: song.id, field, value: next || null })
        }
      }
    }
    return out
  }
  const changes = $derived(look && (fields.length || forAll || names.length) ? tagChanges() : [])

  /** The artist's name in the spelling chosen, inside longer credits too. */
  function respell(credit: string): string {
    const any = [...names]
      .sort((a, b) => b.length - a.length)
      .map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
      .join('|')
    return credit.replace(new RegExp(`(?<![\\p{L}\\p{N}])(?:${any})(?![\\p{L}\\p{N}])`, 'gu'), () => spelling)
  }

  const saveTags = () =>
    run(async () => {
      let send = changes
      if (target === 'database' && send.some((c) => c.field === 'genre')) {
        const settled: EditorChange[] = []
        for (const change of send) {
          const genre = change.field === 'genre' && change.value ? await settleGenres(change.value) : change.value
          if (change.field === 'genre' && change.value && genre === null) return undefined
          settled.push({ ...change, value: genre })
        }
        send = settled
      }
      return applied(await api.editorApply(target, send))
    })

  async function numbersOnline() {
    if (item.album_id === null) return
    busy = true
    try {
      const list = await api.editorTracklist(item.album_id)
      for (const s of list.suggested) {
        if (typed[s.id]) typed[s.id] = { ...typed[s.id], disc_no: String(s.disc_no), track_no: String(s.track_no) }
      }
      toast(t('pf.numbers_found', { release: list.release, tracks: list.tracks }))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('ed.mb_failed'), true)
    } finally {
      busy = false
    }
  }

  const rename = (song: ProblemSong) =>
    run(async () => {
      const pattern = song.track_no ? '{track} {title}' : '{title}'
      const plan = await api.editorRename([song.id], pattern, true)
      const file = plan.files[0]
      if (!file) throw new Error(t('pf.nothing_to_do'))
      if (file.problem) throw new Error(file.problem)
      if (!confirm(t('pf.rename_q', { from: base(file.from), to: base(file.to) }))) return undefined
      return (await api.editorRename([song.id], pattern, false)).batch
    })
  const base = (path: string) => path.replace(/^.*[\\/]/, '')
  const folder = (path: string) => path.replace(/[\\/][^\\/]*$/, '')

  const trash = (ids: number[], ask: string) =>
    run(async () => {
      if (!confirm(ask)) return undefined
      const done = await api.editorMove(ids, { delete: true }, false, { remove_empty: ids.length > 1 })
      const problem = done.files.find((f) => f.problem)?.problem
      if (problem) throw new Error(problem)
      return done.batch
    })

  function replace(song: ProblemSong, e: Event & { currentTarget: HTMLInputElement }) {
    const file = e.currentTarget.files?.[0]
    e.currentTarget.value = ''
    if (file) void run(async () => applied(await api.editorReplace(song.id, file)))
  }

  /** Puts a cover on the songs that don't have it yet. */
  const useCover = (cover: ProblemCover) =>
    run(async () => {
      const res = await fetch(`/api/art/${cover.hash}`)
      if (!res.ok) throw new Error(t('pf.no_picture'))
      const picture = await res.blob()
      const others = songs.filter((s) => s.own_art !== cover.hash).map((s) => s.id)
      return applied(await api.editorCover(target, others, new File([picture], 'cover', { type: picture.type }), 'set'))
    })
  const setCover = (file: File | null, how: 'set' | 'remove' | 'reset') =>
    run(async () => {
      const batch = applied(
        await api.editorCover(
          target,
          songs.map((s) => s.id),
          file,
          how,
        ),
      )
      coverWindow = false
      return batch
    })

  const title = (id: number) => songs.find((s) => s.id === id)?.title ?? ''
  const missing = (list: number[]) => list.map(n).join(', ')

  /** The two albums filed twice, each with its songs. */
  const twins = $derived(
    kind === 'duplicate_albums'
      ? [...new Set(songs.map((s) => s.album_id))].map((id) => ({ id, songs: songs.filter((s) => s.album_id === id) }))
      : [],
  )
</script>

{#snippet where()}
  <fieldset class="where small">
    <legend>{t('pf.save_in')}</legend>
    <label><input type="radio" bind:group={target} value="library" disabled={!canWrite} onchange={keepTarget} /> {t('pf.in_files')}</label>
    <label><input type="radio" bind:group={target} value="database" onchange={keepTarget} /> {t('pf.in_djinn')}</label>
    {#if !canWrite}<span class="muted">{t('pf.view_only')}</span>{/if}
  </fieldset>
{/snippet}

{#snippet listen(song: ProblemSong)}
  <button class="small-button" onclick={() => (playing = playing === song.id ? null : song.id)}
    >{playing === song.id ? t('common.stop') : t('pf.listen')}</button
  >
{/snippet}

{#snippet player(song: ProblemSong)}
  {#if playing === song.id}
    <!-- svelte-ignore a11y_media_has_caption -->
    <audio controls autoplay src="/api/library/problems/listen/{song.id}"></audio>
  {/if}
{/snippet}

<div class="fix">
  {#if failed}
    <p class="small bad">{failed}</p>
  {:else if !look}
    <p class="small muted">{t('common.loading')}</p>
  {:else if LYRICS.includes(kind) && songs[0]}
    <ProblemLyrics {kind} song={songs[0]} {onfixed}>
      {@render listen(songs[0])}
      {@render player(songs[0])}
    </ProblemLyrics>
  {:else if !songs.length}
    <p class="small muted">{t('pf.gone')}</p>
  {:else}
    {#if look.more}<p class="small muted">{t('pf.more', { n: n(songs.length) })}</p>{/if}

    {#if covers}
      {#if look.covers.length}
        <p class="small">
          {look.covers.slice(1).every((c) => c.same_as_first) && look.covers.length > 1 ? t('pf.same_picture') : t('pf.pick_cover')}
        </p>
        {@render where()}
        <div class="covers">
          {#each look.covers as cover (cover.hash)}
            <figure>
              <img src="/api/art/{cover.hash}" alt="" loading="lazy" />
              <figcaption class="small">
                <strong>{t('pf.on_songs', { n: cover.songs.length })}</strong>
                {#if cover.songs.length <= 3}<span class="muted">{cover.songs.map(title).join(', ')}</span>{/if}
                {#if cover.width}<span class="muted">{cover.width} x {cover.height}{cover.bytes ? `, ${size(cover.bytes)}` : ''}</span>{/if}
                <span class="muted">
                  {cover.in_files ? t('pf.inside_files', { n: cover.in_files }) : ''}
                  {cover.folder_files.length ? t('pf.is_file', { file: cover.folder_files.join(', ') }) : ''}
                </span>
                <button class="small-button" disabled={busy} onclick={() => useCover(cover)}>{t('pf.use_all')}</button>
              </figcaption>
            </figure>
          {/each}
        </div>
      {:else}
        {@render where()}
      {/if}
      <button class="small-button" disabled={busy} onclick={() => (coverWindow = true)}>{t('pf.find_cover')}</button>
      {#if coverWindow}
        <CoverWindow
          song={songs[0]}
          count={songs.length}
          {target}
          canEdit={target === 'database' || canWrite}
          {busy}
          onset={(file) => setCover(file, 'set')}
          onremove={() => setCover(null, 'remove')}
          onreset={() => setCover(null, 'reset')}
          onfolderart={() =>
            run(async () =>
              applied(
                await api.editorFolderArt(
                  songs.map((s) => s.id),
                  true,
                ),
              ),
            )}
          onclose={() => (coverWindow = false)}
        />
      {/if}
    {:else if names.length}
      <p class="small">{t('pf.pick_spelling')}</p>
      <div class="choices">
        {#each names as name (name)}
          <label><input type="radio" bind:group={spelling} value={name} /> {name}</label>
        {/each}
        <label class="own">{t('pf.or_type')} <input bind:value={spelling} /></label>
      </div>
    {:else if twins.length}
      <p class="small">{t('pf.keep_one_album')}</p>
      {#each twins as twin (twin.id)}
        <div class="song">
          <strong>{twin.songs[0].album}</strong>
          <span class="small muted">
            {t('pf.on_songs', { n: twin.songs.length })} · {size(twin.songs.reduce((sum, s) => sum + s.size, 0))} · {facts(twin.songs[0])}
          </span>
          <div class="small mono muted">{folder(twin.songs[0].rel_path)}</div>
          <button
            class="small-button danger"
            disabled={busy || !twin.songs.every((s) => s.editable)}
            onclick={() =>
              trash(
                twin.songs.map((s) => s.id),
                t('pf.trash_album_q', { n: twin.songs.length, folder: folder(twin.songs[0].rel_path) }),
              )}>{t('pf.trash_album')}</button
          >
        </div>
      {/each}
    {/if}

    {#if kind === 'track_gaps'}
      {#each look.gaps as gap (gap.disc)}
        <p class="small">
          {t('pf.disc', { n: gap.disc })}
          {gap.missing.length ? t('pf.missing', { list: missing(gap.missing) }) : ''}
          {gap.repeated.length ? t('pf.repeated', { list: missing(gap.repeated) }) : ''}
        </p>
      {/each}
      <button class="small-button" disabled={busy} onclick={numbersOnline}>{t('pf.numbers_online')}</button>
    {/if}

    {#if forAll}
      {#if forAll === 'genre'}<GenreNameList />{/if}
      <label class="field">
        {t('pf.for_all', { field: t(`ed.${forAll}`), n: songs.length })}
        <input
          bind:value={all}
          inputmode={forAll === 'year' ? 'numeric' : undefined}
          list={forAll === 'genre' ? GENRE_LIST_ID : undefined}
        />
      </label>
    {/if}

    {#if (fields.length || files) && !twins.length}
      {#if fields.includes('genre')}<GenreNameList />{/if}
      {#each songs as song (song.id)}
        <div class="song">
          {#if files || songs.length > 1}
            <div class="small">
              <span class="mono muted">{song.rel_path}</span>
              {#if files}<span class="muted"> · {facts(song)}</span>{/if}
              {#if kind === 'duplicates' && song.id === item.other_id}<strong>{t('pf.keeper')}</strong>{/if}
            </div>
          {/if}
          {#if fields.length && typed[song.id]}
            <div class="fields" class:row={songs.length > 1}>
              {#each fields as field (field)}
                <label class="field" class:short={field === 'track_no' || field === 'disc_no' || field === 'year'}>
                  {t(`ed.${field}`)}
                  <input
                    bind:value={typed[song.id][field]}
                    class:changed={(typed[song.id][field] ?? '').trim() !== value(song, field)}
                    list={field === 'genre' ? GENRE_LIST_ID : undefined}
                  />
                </label>
              {/each}
            </div>
          {/if}
          {#if files}
            <div class="actions">
              {@render listen(song)}
              {#if kind === 'name_mismatch'}
                <button class="small-button" disabled={busy || !song.editable} onclick={() => rename(song)}>{t('pf.rename')}</button>
              {/if}
              <label class="button small-button" class:off={busy || !song.editable}>
                {t('pf.replace')}
                <input type="file" accept="audio/*,.flac,.m4a,.ogg" disabled={busy || !song.editable} onchange={(e) => replace(song, e)} />
              </label>
              <button
                class="small-button danger"
                disabled={busy || !song.editable}
                onclick={() => trash([song.id], t('pf.trash_q', { file: song.rel_path }))}>{t('pf.trash')}</button
              >
              {#if !song.editable}<span class="small muted">{t('pf.view_only_file')}</span>{/if}
            </div>
            {@render player(song)}
          {/if}
        </div>
      {/each}
    {/if}

    {#if fields.length || forAll || names.length}
      {@render where()}
      <button class="primary" disabled={busy || !changes.length} onclick={saveTags}>
        {t('pf.save', { n: new Set(changes.map((c) => c.id)).size })}
      </button>
    {/if}
    {#if kind === 'no_length_header'}
      <button
        class="primary"
        disabled={busy || !canWrite}
        onclick={() =>
          run(
            async () =>
              (
                await api.editorMp3Length(
                  songs.map((s) => s.id),
                  false,
                )
              ).batch,
          )}>{t('pf.add_length')}</button
      >
      {#if !canWrite}<span class="small muted">{t('pf.view_only_file')}</span>{/if}
    {/if}
  {/if}
</div>

<style>
  .fix {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    margin: 8px 0 4px;
    padding: 12px;
    border: 1px solid var(--edge);
    border-radius: 10px;
    background: var(--surface-2);
  }

  .fix > * {
    margin: 0;
  }

  .where {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .where legend {
    float: left;
    padding: 0;
  }

  .where label,
  .choices label {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 18px;
  }

  .covers {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
  }

  figure {
    width: 180px;
    margin: 0;
  }

  figure img {
    width: 180px;
    height: 180px;
    border-radius: 8px;
    object-fit: contain;
    background: var(--surface);
  }

  figcaption {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    margin-top: 6px;
  }

  .song {
    width: 100%;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }

  .fields {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 4px 0;
  }

  .field {
    flex: 1 1 200px;
    min-width: 0;
    max-width: 460px;
    font-size: 0.85rem;
  }

  .field.short {
    flex: 0 0 84px;
  }

  input.changed {
    border-color: var(--accent);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
  }

  label.button {
    position: relative;
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    cursor: pointer;
  }

  label.button.off {
    opacity: 0.5;
    cursor: default;
  }

  label.button input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
  }

  label.button:focus-within {
    outline: 2px solid var(--accent);
  }

  audio {
    width: min(420px, 100%);
    margin-top: 6px;
  }

  .bad {
    color: var(--bad);
  }
</style>
