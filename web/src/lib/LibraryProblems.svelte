<script module lang="ts">
  import type { ProblemItem, ProblemKind, ProblemSummary } from './types'

  /** The page as it was left, shown at once when it's opened again while the
   * counts are worked out afresh. */
  const kept: { summary: ProblemSummary | null; open: ProblemKind | null; items: ProblemItem[] } = {
    summary: null,
    open: null,
    items: [],
  }
</script>

<script lang="ts">
  import { findInEditor, openInEditor } from './editorJump.svelte'
  // Admin > Library > Problems: what the last library check couldn't add,
  // songs that won't play or whose tags couldn't be read, and gaps in the
  // tags, each opening in place (ProblemFix) to be put right. Rows that are
  // fine as they are can be marked so, and whole kinds hidden.
  import { api } from './api'
  import { app, toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import { parseReports, reportShort } from './reports'
  import { onMount, untrack } from 'svelte'
  import { unlocked } from './protected.svelte'
  import QuarantineWindow from './QuarantineWindow.svelte'
  import ProblemFix from './ProblemFix.svelte'
  import type { LyricsClean, Mp3Check, ProblemCount } from './types'

  /** A problem kind's name and what to do about it (`prob.<kind>`, `prob.<kind>_hint`). */
  const about = (kind: ProblemKind) => ({ label: t(`prob.${kind}`), hint: t(`prob.${kind}_hint`) })

  let summary = $state<ProblemSummary | null>(kept.summary)
  let open = $state<ProblemKind | null>(kept.open)
  let items = $state<ProblemItem[]>(kept.items)
  let loading = $state(false)
  /** The counts are being worked out again. */
  let counting = $state(false)
  /** The row opened to fix, by its key. */
  let fixing = $state<string | null>(null)
  /** Rows put right or marked as fine, still shown with an Undo. */
  let settled = $state<Record<string, { batch: number | null; fine: boolean }>>({})

  $effect(() => {
    kept.summary = summary
    kept.open = open
    kept.items = items.filter((i) => !settled[i.key])
  })
  /** Songs just marked as having no words: off the list on the server, shown
   * here with an Undo until it's opened again. */
  let noWords = $state<Record<number, boolean>>({})
  const onList = $derived(items.filter((i) => !settled[i.key] && (i.track_id === null || !noWords[i.track_id])).length)
  /** The Quarantine window is open. */
  let quarantining = $state(false)

  const shown = (k: ProblemCount) => k.count > 0 && !k.hidden
  const trouble = $derived(summary?.kinds.filter((k) => k.trouble && shown(k)) ?? [])
  const gaps = $derived(summary?.kinds.filter((k) => !k.trouble && shown(k)) ?? [])
  const hidden = $derived(summary?.kinds.filter((k) => k.hidden) ?? [])
  const openCount = $derived(summary?.kinds.find((k) => k.kind === open)?.count ?? 0)

  async function load() {
    counting = true
    try {
      // Counts from a while ago at once, then today's.
      if (!summary) summary = await api.libraryProblems(true)
      summary = await api.libraryProblems()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.load_failed'), true)
    } finally {
      counting = false
    }
  }

  onMount(async () => {
    await load()
    // The list kept from last time may have changed since.
    if (open && !fixing && !Object.keys(settled).length) await refreshList(open)
  })

  async function refreshList(kind: ProblemKind) {
    try {
      const page = await api.libraryProblemList(kind)
      if (open === kind && !fixing) items = page
    } catch {
      // The kept list stays.
    }
  }

  // Counting takes a moment in a big library: once for several fixes.
  let countSoon: ReturnType<typeof setTimeout> | undefined
  function loadSoon() {
    clearTimeout(countSoon)
    countSoon = setTimeout(() => void load(), 1500)
  }

  function fixed(item: ProblemItem, batch: number | null, fine = false) {
    settled = { ...settled, [item.key]: { batch, fine } }
    if (fixing === item.key) fixing = null
    loadSoon()
  }

  /** Put right in the panel; a reported song's reports go with it. */
  async function fixedHere(item: ProblemItem, kind: ProblemKind, batch: number | null) {
    if (kind === 'reported' && item.track_id !== null) await api.clearSongReports(item.track_id).catch(() => {})
    fixed(item, batch)
  }

  async function markFine(item: ProblemItem, kind: ProblemKind) {
    try {
      // Copies are also told apart by the jukebox.
      if (kind === 'duplicates' && item.track_id !== null && item.other_id !== null) {
        await api.notDuplicates([item.track_id, item.other_id])
        settled = { ...settled, [item.key]: { batch: null, fine: false } }
        loadSoon()
        return
      }
      if (kind === 'wrong_lyrics' || kind === 'odd_lyrics') {
        if (item.track_id !== null) await api.reviewLyrics(item.track_id, 'right')
      } else {
        await api.setProblemFine(kind, item.key, true)
      }
      fixed(item, null, true)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  async function undo(item: ProblemItem, kind: ProblemKind) {
    const was = settled[item.key]
    try {
      if (was.fine && (kind === 'wrong_lyrics' || kind === 'odd_lyrics')) {
        if (item.track_id !== null) await api.reviewLyrics(item.track_id, null)
      } else if (was.fine) {
        await api.setProblemFine(kind, item.key, false)
      } else if (was.batch !== null) {
        const batch = was.batch
        await unlocked(() => api.editorUndo(batch))
      }
      const { [item.key]: _back, ...rest } = settled
      settled = rest
      loadSoon()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  async function listAgain(kind: ProblemKind) {
    try {
      await api.forgetProblemsFine(kind)
      await load()
      show(kind, true)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  /** Something being done to a whole list. */
  let working = $state<{ done: number; total: number } | null>(null)

  async function everyItem(kind: ProblemKind): Promise<ProblemItem[]> {
    const all: ProblemItem[] = []
    for (;;) {
      const page = await api.libraryProblemList(kind, all.length)
      all.push(...page)
      if (page.length < 100) return all
    }
  }

  async function wholeList(kind: ProblemKind, act: (all: ProblemItem[]) => Promise<string>) {
    if (working) return
    working = { done: 0, total: 0 }
    try {
      toast(await act(await everyItem(kind)))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    } finally {
      working = null
      await load()
      if (open === kind) show(kind, true)
    }
  }

  /** Gives albums whose covers are one picture saved twice the copy most of
   * their songs have: in the files where DJINN may change them. */
  const settleCovers = () =>
    wholeList('cover_differs', async (all) => {
      const same = all.filter((i) => i.same_picture)
      if (!same.length) return t('prob.no_same')
      if (!confirm(t('prob.settle_q', { n: same.length }))) return t('prob.nothing_changed')
      let albums = 0
      for (const [i, item] of same.entries()) {
        working = { done: i, total: same.length }
        const look = await api.problemLook('cover_differs', item, [])
        const cover = look.covers[0]
        if (!cover) continue
        const others = look.songs.filter((s) => s.own_art !== cover.hash)
        const res = await fetch(`/api/art/${cover.hash}`)
        if (!res.ok || !others.length) continue
        const picture = await res.blob()
        const file = new File([picture], 'cover', { type: picture.type })
        const target = others.every((s) => s.editable) ? 'library' : 'database'
        const done = await unlocked(() => api.editorCover(target, others.map((s) => s.id), file, 'set'))
        if (!done.failed.length) albums++
      }
      return t('prob.settled_covers', { n: albums })
    })

  const addLengths = () =>
    wholeList('no_length_header', async (all) => {
      const ids = all.flatMap((i) => (i.track_id === null ? [] : [i.track_id]))
      if (!confirm(t('prob.lengths_q', { n: ids.length }))) return t('prob.nothing_changed')
      let batch: number | null = null
      let done = 0
      for (let at = 0; at < ids.length; at += 50) {
        working = { done: at, total: ids.length }
        const into: number | null = batch
        const part: Awaited<ReturnType<typeof api.editorMp3Length>> = await unlocked(() => api.editorMp3Length(ids.slice(at, at + 50), false, into))
        batch = part.batch ?? batch
        done += part.files.filter((f) => !f.problem).length
      }
      return t('prob.lengths_done', { done, n: ids.length })
    })

  const listenToAll = () =>
    wholeList('odd_lyrics', async (all) => {
      const { songs } = await api.checkLyrics(all.flatMap((i) => (i.track_id === null ? [] : [i.track_id])).slice(0, 5000))
      return t('prob.will_listen', { n: songs })
    })

  /** Kinds put right outside DJINN, or with one button for the whole list. */
  const NO_FIX: ProblemKind[] = ['missing_folder', 'unreadable', 'bad_name', 'unsupported', 'vanished', 'no_loudness']
  /** What's odd about a text comes as names of signs. */
  const oddWords = (detail: string) => detail.split(' ').filter(Boolean).map((s) => t(`sign.${s}`)).join(' · ')

  // A finished library check may have changed everything.
  let lastDone: boolean | undefined
  $effect(() => {
    const done = app.scan?.done
    if (done && lastDone === false) {
      load()
      // Fixing a song's file starts a check too: the list stays put while
      // it's being worked through.
      if (open && !untrack(() => fixing || Object.keys(settled).length)) refreshList(open)
    }
    lastDone = done
  })

  async function show(kind: ProblemKind, again = false) {
    if (open === kind && !again) {
      open = null
      return
    }
    open = kind
    items = []
    noWords = {}
    settled = {}
    fixing = null
    await more()
  }

  async function more() {
    if (!open) return
    loading = true
    try {
      const kind = open
      const page = await api.libraryProblemList(kind, onList)
      if (open === kind) items = [...items, ...page]
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.list_failed'), true)
    } finally {
      loading = false
    }
  }

  async function done(item: ProblemItem) {
    if (item.track_id === null) return
    try {
      await api.clearSongReports(item.track_id)
      items = items.filter((i) => i !== item)
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.clear_failed'), true)
    }
  }

  async function setNoWords(item: ProblemItem, on: boolean) {
    const id = item.track_id
    if (id === null) return
    try {
      await api.setNoWords([id], on)
      noWords = { ...noWords, [id]: on }
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  async function setHidden(kind: ProblemKind, hide: boolean) {
    if (!summary) return
    const kinds = summary.kinds.filter((k) => (k.kind === kind ? hide : k.hidden)).map((k) => k.kind)
    try {
      await api.hideLibraryProblems(kinds)
      if (hide && open === kind) open = null
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.save_failed'), true)
    }
  }

  async function checkAgain() {
    try {
      const { status } = await api.rescan()
      toast(status === 'started' ? t('admin.checking') : t('admin.already_checking'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('admin.check_failed'), true)
    }
  }

  const n = (x: number) => x.toLocaleString(locale.code)
  let mp3 = $state<Mp3Check | null>(null)

  async function loadMp3() {
    try {
      mp3 = await api.mp3Check()
    } catch {
      // Shown next time.
    }
  }

  $effect(() => {
    void loadMp3()
    const timer = setInterval(() => {
      if (mp3?.running) void loadMp3().then(load)
    }, 5000)
    return () => clearInterval(timer)
  })

  async function mp3Again() {
    try {
      await api.mp3CheckAgain()
      toast(t('prob.mp3_again'))
      await loadMp3()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.start_failed'), true)
    }
  }

  // How long songs that went missing are listed.
  let vanishedDays = $state(30)
  $effect(() => {
    api
      .vanishedDays()
      .then((r) => (vanishedDays = r.days))
      .catch(() => {})
  })
  async function setVanishedDays(days: number) {
    try {
      await api.setVanishedDays(days)
      vanishedDays = days
      await load()
      show('vanished', true)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('prob.load_failed'), true)
    }
  }

  async function measure() {
    try {
      await api.measureLoudness()
      toast(t('prob.measuring'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.start_failed'), true)
    }
  }

  let cleaning = $state<LyricsClean | null>(null)

  async function pollClean() {
    try {
      cleaning = await api.lyricsCleanStatus()
    } catch {
      /* status is best effort */
    }
  }

  async function cleanLyrics() {
    try {
      await unlocked(() => api.cleanLyrics())
      toast(t('prob.cleaning'))
      await pollClean()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.start_failed'), true)
    }
  }

  $effect(() => {
    void pollClean()
    const timer = setInterval(() => {
      if (cleaning?.running) void pollClean().then(load)
    }, 3000)
    return () => clearInterval(timer)
  })

  const folder = (path: string) => path.replace(/[\\/][^\\/]*$/, '')
  const name = (path: string) => path.replace(/^.*[\\/]/, '')
</script>

{#snippet kindRow(k: ProblemCount)}
  <div class="kind">
    <button class="row" class:open={open === k.kind} aria-expanded={open === k.kind} onclick={() => show(k.kind)}>
      <span class="chevron" aria-hidden="true"></span>
      <span class="grow">{about(k.kind).label}</span>
      <span class="count">{n(k.count)}</span>
    </button>
    {#if open === k.kind}
      <div class="detail">
        <p class="small muted">{about(k.kind).hint}</p>
        <!-- This list's tools, at the top so they're seen before a long list. -->
        <div class="actions tools">
          {#if k.kind === 'no_loudness'}
            <button class="small-button" onclick={measure}>{t('prob.measure')}</button>
          {/if}
          {#if k.kind === 'vanished'}
            <label class="small days">
              {t('prob.vd_label')}
              <select value={vanishedDays} onchange={(e) => setVanishedDays(Number(e.currentTarget.value))}>
                {#each [7, 14, 30, 90] as days (days)}
                  <option value={days}>{t('prob.vd_days', { n: days })}</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if k.kind === 'no_length_header'}
            <button class="small-button" onclick={mp3Again}>{t('prob.read_again')}</button>
          {/if}
          {#if k.kind === 'no_length_header'}
            <button class="small-button" onclick={addLengths} disabled={!!working}>{t('prob.add_all')}</button>
          {/if}
          {#if k.kind === 'cover_differs'}
            <button class="small-button" onclick={settleCovers} disabled={!!working}>{t('prob.settle_same')}</button>
          {/if}
          {#if k.kind === 'odd_lyrics'}
            <button class="small-button" onclick={listenToAll} disabled={!!working}>{t('prob.listen_all')}</button>
          {/if}
          {#if k.kind === 'wrong_lyrics' || k.kind === 'odd_lyrics'}
            <a class="button small-button" href="/api/lyrics/verify/report.zip?odd={k.kind === 'odd_lyrics'}" download>{t('lvf.report')}</a>
          {/if}
          {#if working}
            <span class="small muted">{working.total ? t('prob.doing', { done: n(working.done), total: n(working.total) }) : t('common.loading')}</span>
          {/if}
          {#if k.kind === 'junk_lyrics'}
            <button class="small-button" onclick={cleanLyrics} disabled={cleaning?.running}>
              {t('prob.clean_lyrics')}
            </button>
            {#if cleaning?.running}
              <span class="small muted">{t('prob.cleaning_n', { done: n(cleaning.done), total: n(cleaning.total) })}</span>
            {:else if cleaning?.finished_at && cleaning.cleaned > 0}
              <span class="small muted">{t('prob.cleaned_n', { cleaned: n(cleaning.cleaned) })}</span>
            {/if}
          {/if}
          <button class="small-button" onclick={() => setHidden(k.kind, true)}>{t('prob.hide')}</button>
          {#if k.fine}
            <button class="small-button" onclick={() => listAgain(k.kind)}>{t('prob.list_fine', { n: k.fine })}</button>
          {/if}
        </div>
        <ul class="items">
          {#each items as item, i (i)}
            {@const over = settled[item.key]}
            <li class:over={!!over}>
              {#if k.per_album}
                <a href="#/album/{item.album_id}">{item.album}</a>
                <span class="muted"> · {item.artist}</span>
                {#if item.path}<div class="path small mono">{folder(item.path)}</div>{/if}
                {#if item.detail}<div class="small muted">{item.detail}</div>{/if}
              {:else if item.track_id !== null}
                {#if item.album_id !== null}
                  <a href="#/album/{item.album_id}">{item.title}</a>
                {:else}
                  <span>{item.title}</span>
                {/if}
                {#if item.artist}<span class="muted"> · {item.artist}</span>{/if}
                <div class="path small mono">{item.path}</div>
                {#if k.kind === 'reported'}
                  {#each parseReports(item.detail) as report, r (r)}
                    <div class="small">
                      {reportShort(report.reason)}{#if report.note}: <span class="muted">{report.note}</span
                        >{/if}
                    </div>
                  {/each}
                  <button class="small-button done" onclick={() => done(item)}>{t('prob.done')}</button>
                {:else if k.kind === 'reported_lyrics'}
                  {#each parseReports(item.detail) as report, r (r)}
                    <div class="small">
                      {reportShort(report.reason)}{#if report.note}: <span class="muted">{report.note}</span
                        >{/if}
                    </div>
                  {/each}
                  <button class="small-button done" onclick={() => done(item)}>{t('prob.done')}</button>
                {:else if k.kind === 'duplicates'}
                  <div class="small muted">{t('prob.copy_of', { file: name(item.detail) })}</div>
                {:else if k.kind === 'odd_lyrics'}
                  <div class="small muted">{oddWords(item.detail)}</div>
                {:else if item.detail}<div class="small muted">{item.detail}</div>{/if}
                {#if k.kind === 'no_lyrics' && !over}
                  {#if noWords[item.track_id]}
                    <span class="small muted">{t('lyrics.no_words_marked')}</span>
                    <button class="small-button done" onclick={() => setNoWords(item, false)}>{t('ed.undo')}</button>
                  {:else}
                    <button class="small-button done" title={t('lyrics.no_words_title')} onclick={() => setNoWords(item, true)}
                      >{t('lyrics.no_words')}</button
                    >
                  {/if}
                {/if}
                {#if k.kind === 'vanished' && item.title}
                  <button
                    class="small-button done"
                    title={t('prob.look_title')}
                    onclick={() => findInEditor([item.title ?? ''])}>{t('prob.look')}</button
                  >
                {/if}
              {:else}
                {#if item.path}
                  <div>{name(item.path)}</div>
                  <div class="path small mono">{folder(item.path)}</div>
                {/if}
                {#if item.detail && k.kind !== 'unsupported'}<div class="small muted">{item.detail}</div>{/if}
              {/if}
              {#if over}
                <span class="small ok">{over.fine ? t('prob.marked_fine') : t('prob.fixed')}</span>
                {#if over.fine || over.batch !== null}
                  <button class="small-button done" onclick={() => undo(item, k.kind)}>{t('ed.undo')}</button>
                {/if}
              {:else}
                {#if !NO_FIX.includes(k.kind) && !(item.track_id !== null && noWords[item.track_id])}
                  <button
                    class="small-button done"
                    aria-expanded={fixing === item.key}
                    onclick={() => (fixing = fixing === item.key ? null : item.key)}
                    >{fixing === item.key ? t('common.close') : t('prob.fix_here')}</button
                  >
                  {#if k.kind === 'artist_variants'}
                    <button class="small-button done" onclick={() => findInEditor(item.detail.split('  /  '))}>{t('prob.fix')}</button>
                  {:else if k.kind === 'duplicate_albums'}
                    <button
                      class="small-button done"
                      title={t('prob.compare_title')}
                      onclick={() => findInEditor([item.album ?? '', /Also filed as "([^"]+)"/.exec(item.detail)?.[1] ?? ''])}
                      >{t('prob.compare')}</button
                    >
                  {:else if item.path}
                    <button class="small-button done" onclick={() => openInEditor(folder(item.path ?? ''))}>{t('prob.fix')}</button>
                  {:else if item.album ?? item.artist}
                    <button class="small-button done" onclick={() => findInEditor([item.album ?? item.artist ?? ''])}>{t('prob.fix')}</button>
                  {/if}
                {/if}
                {#if !(item.track_id !== null && noWords[item.track_id]) && k.kind !== 'reported' && k.kind !== 'reported_lyrics'}
                  <button class="small-button done" title={t('prob.fine_title')} onclick={() => markFine(item, k.kind)}
                    >{k.kind === 'duplicates' ? t('prob.not_copies') : k.kind === 'wrong_lyrics' || k.kind === 'odd_lyrics' ? t('pl.right') : t('prob.fine')}</button
                  >
                {/if}
                {#if fixing === item.key}
                  <ProblemFix kind={k.kind} {item} onfixed={(batch) => fixedHere(item, k.kind, batch)} />
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
        {#if onList < openCount}
          <div class="actions">
            <button class="small-button" disabled={loading} onclick={more}>{t('common.show_more')}</button>
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/snippet}

{#if quarantining && summary}
  <QuarantineWindow
    problems={summary.kinds.filter((k) => k.songs && k.count > 0)}
    onclose={() => (quarantining = false)}
    ondone={() => {
      load()
      if (open) show(open, true)
    }}
  />
{/if}

<section class="card">
  <h2>
    {t('prob.title')}
    {#if counting && summary}<span class="small muted counting">{t('prob.counting')}</span>{/if}
    {#if summary && summary.trouble > 0}<span class="badge">{n(summary.trouble)}</span>{/if}
  </h2>
  <p class="small muted">
    {t('prob.intro')}
  </p>
  {#if !summary}
    <p class="small muted">{t('common.loading')}</p>
  {:else}
    {#if trouble.length}
      <h3>{t('prob.needs')}</h3>
      {#each trouble as k (k.kind)}{@render kindRow(k)}{/each}
    {:else}
      <p class="small">{t('prob.all_good')}</p>
    {/if}
    {#if gaps.length}
      <h3>{t('prob.worth')}</h3>
      {#each gaps as k (k.kind)}{@render kindRow(k)}{/each}
    {/if}
    {#if hidden.length}
      <p class="small muted">
        {t('prob.hidden')}
        {#each hidden as k, i (k.kind)}{#if i > 0},
          {/if}<button class="link" onclick={() => setHidden(k.kind, false)}
            >{about(k.kind).label} ({n(k.count)})</button
          >{/each}{t('prob.show_again')}
      </p>
    {/if}
    {#if mp3 && mp3.total}
      <p class="small muted">
        {t('prob.thorough', { done: n(mp3.checked), total: n(mp3.total) })}{#if mp3.running}{t('prob.working')}{/if}{#if mp3.missing}{t(
            'prob.missing',
            { n: n(mp3.missing) },
          )}{/if}.
      </p>
    {/if}
    <div class="actions">
      <a class="button small-button" href="/api/library/problems.csv" download>{t('prob.csv')}</a>
      <button class="small-button" title={t('prob.quarantine_title')} onclick={() => (quarantining = true)}
        >{t('prob.quarantine')}</button
      >
      <button class="small-button" onclick={checkAgain}>{t('prob.check_again')}</button>
    </div>
  {/if}
</section>

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  h3 {
    margin: 8px 0 0;
    font-size: 0.95rem;
  }

  .badge {
    min-width: 22px;
    padding: 1px 8px;
    border-radius: 999px;
    background: var(--bad);
    color: #fff;
    font-size: 0.8rem;
    text-align: center;
  }

  .kind {
    border-bottom: 1px solid var(--line);
  }

  .row {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 8px;
    padding: 10px 4px;
    background: none;
    color: inherit;
    text-align: left;
  }

  .row:hover {
    background: var(--surface-2);
  }

  .row.open {
    font-weight: 600;
  }

  /* A small arrow that turns down when the list is open. */
  .chevron {
    flex: none;
    width: 8px;
    height: 8px;
    margin: 0 4px 0 2px;
    border-right: 2px solid var(--muted);
    border-bottom: 2px solid var(--muted);
    transform: rotate(-45deg);
    transition: transform 0.15s;
  }

  .row.open .chevron {
    transform: rotate(45deg);
  }

  .grow {
    flex: 1;
  }

  .count {
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }

  .detail {
    padding: 0 4px 12px;
  }

  .items {
    margin: 8px 0;
    padding: 0;
    list-style: none;
  }

  .items li {
    padding: 6px 0;
    border-top: 1px solid var(--line);
    overflow-wrap: anywhere;
  }

  .items .over {
    opacity: 0.65;
  }

  .ok {
    color: var(--ok);
  }

  .counting {
    font-weight: 400;
  }

  /* List rows otherwise get plain buttons. */
  .items .done {
    margin: 6px 4px 0 0;
    padding: 0 12px;
    background: var(--surface-2);
  }

  .path {
    color: var(--muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .actions.tools {
    margin-bottom: 10px;
  }

  .link {
    display: inline;
    min-height: 0;
    padding: 0;
    background: none;
    color: var(--accent);
    text-decoration: underline;
  }
  .days {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    gap: 0.4rem;
  }
  .days select {
    width: auto;
  }
</style>
