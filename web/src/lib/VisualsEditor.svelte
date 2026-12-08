<script lang="ts">
  // Picks the visualizers a node screen takes turns with, and how each one
  // looks: a gallery of thumbnails, and a style's settings with a live
  // preview when one is opened. For the house (Admin > Visualizers) and for
  // a node of its own (its screen settings). MilkDrop presets are listed
  // apart: DJINN's own, then the ones an admin added (uploaded here on Main;
  // a node's page lists Main's through the node). Added presets are kept in
  // groups (a pack and its folders), browsed one group at a time.
  import { t } from './i18n.svelte'
  import { onMount } from 'svelte'
  import { isMilkStyle, type VisualStyle } from './nodeVisual'
  import { ADDED, addedName, milkId, MilkVisual, presetText } from './milkVisual'
  import {
    DEFAULT_LOOK,
    fakePcm,
    fakeSound,
    lookOf,
    MILK_STYLES,
    Preview,
    STYLES,
    styleInfo,
    thumbnail,
    type Look,
    type StyleInfo,
    type Visuals,
  } from './visuals'

  let { value, onchange }: { value: Visuals; onchange: (visuals: Visuals) => void } = $props()

  /** On a node's own page, which lists Main's presets through the node and
   * can't add any. */
  const onNode = location.pathname.startsWith('/node')
  const milkBase = onNode ? '/api/node/milkdrop' : '/api/visuals/milkdrop'

  let thumbs = $state<Record<string, string>>({})
  /** The style whose settings are open. */
  let open = $state<VisualStyle | null>(null)
  let previewCanvas = $state<HTMLCanvasElement | null>(null)
  let previewFrame = $state<HTMLIFrameElement | null>(null)

  /** Added presets shown at a time. */
  const PAGE = 60
  /** Presets an admin added, by name, with the group each is kept in. */
  let added = $state<{ name: string; group: string; bytes: number; thumb?: number }[]>([])
  let addedFailed = $state(false)
  let filter = $state('')
  /** The group being looked at: '' for all, `LOOSE` for presets in none. */
  const LOOSE = '\n'
  let group = $state('')
  /** The group typed or picked to move presets into. */
  let moveTo = $state('')
  let groupError = $state('')
  /** How many of the added (and matching) presets are shown. */
  let showing = $state(PAGE)
  let uploading = $state('')
  let uploadNote = $state('')
  let uploadError = $state('')

  onMount(() => {
    for (const { style } of [...STYLES, ...MILK_STYLES]) {
      void thumbnail(style).then((url) => (thumbs[style] = url))
    }
    void loadAdded()
  })

  async function loadAdded() {
    try {
      const res = await fetch(milkBase)
      if (!res.ok) throw new Error(String(res.status))
      added = await res.json()
      addedFailed = false
      // A group emptied by a move or removal: up to the nearest one left.
      if (group === LOOSE && !added.some((a) => a.group === '')) group = ''
      while (group !== '' && group !== LOOSE && !added.some((a) => within(a.group, group))) {
        group = group.split('/').slice(0, -1).join('/')
      }
    } catch {
      addedFailed = true
    }
  }

  const addedStyle = (name: string) => `${ADDED}${name}` as VisualStyle
  /** Whether a preset's group is `of` or inside it. */
  const within = (kept: string, of: string) =>
    of === '' ? true : of === LOOSE ? kept === '' : kept === of || kept.startsWith(`${of}/`)
  /** Every group with how many presets it holds, its own groups' included. */
  const groupCounts = $derived.by(() => {
    const counts = new Map<string, number>()
    for (const { group: kept } of added) {
      const parts = kept ? kept.split('/') : []
      for (let i = 1; i <= parts.length; i++) {
        const path = parts.slice(0, i).join('/')
        counts.set(path, (counts.get(path) ?? 0) + 1)
      }
    }
    return counts
  })
  const loose = $derived(added.filter((a) => a.group === '').length)
  /** The groups right inside the one looked at, by name. */
  const childGroups = $derived.by(() => {
    if (group === LOOSE) return []
    const depth = group ? group.split('/').length + 1 : 1
    return [...groupCounts.keys()]
      .filter((path) => path.split('/').length === depth && within(path, group))
      .sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true }))
  })
  /** The way down to the group looked at, for going back up. */
  const trail = $derived(
    group && group !== LOOSE ? group.split('/').map((part, i, all) => ({ part, path: all.slice(0, i + 1).join('/') })) : [],
  )
  const allGroups = $derived([...groupCounts.keys()].sort((a, b) => a.localeCompare(b)))
  /** A real group (not all, not loose) is being looked at. */
  const inGroup = $derived(group !== '' && group !== LOOSE)
  const matching = $derived.by(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean)
    return added.filter(
      (a) => within(a.group, group) && words.every((w) => `${a.name} ${a.group}`.toLowerCase().includes(w)),
    )
  })
  function showGroup(path: string) {
    group = path
    showing = PAGE
    groupError = ''
  }
  const lastPart = (path: string) => path.split('/').pop() ?? path
  const shownAdded = $derived(matching.slice(0, showing))

  // Thumbnails of the added presets on screen: the one Main keeps, else
  // drawn here one at a time and handed to Main to keep (a node's page only
  // draws them).
  $effect(() => {
    for (const { name, thumb } of shownAdded) {
      const style = addedStyle(name)
      if (style in thumbs) continue
      const address = `${milkBase}/${encodeURIComponent(name)}`
      if (thumb && !onNode) {
        thumbs[style] = `${address}/thumb?t=${thumb}`
        continue
      }
      thumbs[style] = ''
      presetText(milkBase, name)
        .then((text) => thumbnail(style, text))
        .then(
          (url) => {
            thumbs[style] = url
            if (url && !onNode) void keepThumb(address, url)
          },
          () => {},
        )
    }
  })

  /** Hands a drawn thumbnail to Main to keep. */
  async function keepThumb(address: string, url: string) {
    try {
      // Decoded here: the page's rules don't let it fetch data: addresses.
      const base64 = url.slice(url.indexOf(',') + 1)
      const jpeg = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0))
      await fetch(`${address}/thumb`, { method: 'PUT', headers: { 'content-type': 'image/jpeg' }, body: jpeg })
    } catch {
      // Drawn again next time.
    }
  }

  /** A style's name and description, an added preset's included. */
  function infoFor(style: VisualStyle): StyleInfo | undefined {
    const name = addedName(style)
    if (name === null) return styleInfo(style)
    return { style, chip: true, milk: true, name, about: t('ve.milk_added_about') }
  }

  async function upload(files: FileList | null) {
    if (!files?.length) return
    uploadError = ''
    uploadNote = ''
    let count = 0
    let skipped = 0
    for (const file of Array.from(files)) {
      uploading = file.name
      try {
        const into = inGroup ? `&group=${encodeURIComponent(group)}` : ''
        const res = await fetch(`${milkBase}?name=${encodeURIComponent(file.name)}${into}`, { method: 'POST', body: file })
        const data = await res.json().catch(() => null)
        if (!res.ok) throw new Error(data?.error ?? t('api.failed', { status: res.status }))
        count += data.added + data.replaced
        skipped += data.skipped
      } catch (e) {
        uploadError = `${file.name}: ${e instanceof Error ? e.message : String(e)}`
      }
    }
    uploading = ''
    uploadNote = t('ve.milk_uploaded', { n: count }) + (skipped ? ` ${t('ve.milk_skipped', { n: skipped })}` : '')
    // Changed presets draw anew.
    for (const style of Object.keys(thumbs)) if (style.startsWith(ADDED)) delete thumbs[style]
    await loadAdded()
  }

  async function removeAdded(style: VisualStyle) {
    const name = addedName(style)
    if (name === null || !confirm(t('ve.milk_remove_q', { name }))) return
    const res = await fetch(`${milkBase}/${encodeURIComponent(name)}`, { method: 'DELETE' })
    if (!res.ok) {
      uploadError = t('api.failed', { status: res.status })
      return
    }
    open = null
    delete thumbs[style]
    const styles = value.styles.filter((s) => s !== style)
    if (styles.length && styles.length !== value.styles.length) save({ styles })
    await loadAdded()
  }

  /** Sends a group change; true when it went through. */
  async function groupCall(path: string, init: RequestInit): Promise<unknown> {
    groupError = ''
    try {
      const res = await fetch(`/api/visuals/milkdrop-groups${path}`, init)
      const data = await res.json().catch(() => null)
      if (!res.ok) throw new Error(data?.error ?? t('api.failed', { status: res.status }))
      return data ?? {}
    } catch (e) {
      groupError = e instanceof Error ? e.message : String(e)
      return null
    }
  }

  /** Moves presets into the group typed or picked. */
  async function moveInto(names: string[]) {
    const to = moveTo.trim()
    if (!names.length || !to) return
    const json = { 'content-type': 'application/json' }
    const done = await groupCall('/move', { method: 'POST', headers: json, body: JSON.stringify({ names, group: to }) })
    if (done) await loadAdded()
  }

  async function renameGroup() {
    const to = prompt(t('ve.milk_group_rename_q', { group }), group)?.trim()
    if (!to || to === group) return
    const json = { 'content-type': 'application/json' }
    const done = await groupCall('/rename', { method: 'POST', headers: json, body: JSON.stringify({ from: group, to }) })
    if (!done) return
    await loadAdded()
    showGroup(to.split('/').map((p) => p.trim()).filter(Boolean).join('/'))
  }

  async function removeGroup() {
    const n = groupCounts.get(group) ?? 0
    if (!confirm(t('ve.milk_group_remove_q', { group, n }))) return
    const done = (await groupCall(`?name=${encodeURIComponent(group)}`, { method: 'DELETE' })) as {
      removed?: string[]
    } | null
    if (!done) return
    const gone = new Set((done.removed ?? []).map(addedStyle))
    for (const style of gone) delete thumbs[style]
    if (open && gone.has(open)) open = null
    const styles = value.styles.filter((s) => !gone.has(s as VisualStyle))
    if (styles.length && styles.length !== value.styles.length) save({ styles })
    showGroup(group.split('/').slice(0, -1).join('/'))
    await loadAdded()
  }

  /** Every matching added preset into the rotation, or out of it. */
  function allMatching(on: boolean) {
    const these = matching.map((a) => addedStyle(a.name))
    const styles = on
      ? [...value.styles, ...these.filter((s) => !value.styles.includes(s))]
      : value.styles.filter((s) => !these.includes(s))
    if (styles.length) save({ styles })
  }
  const inRotation = $derived(value.styles.filter(isMilkStyle).length)

  function save(change: Partial<Visuals>) {
    onchange({ ...value, ...change })
  }

  function toggle(style: VisualStyle, on: boolean) {
    const styles = on ? [...value.styles, style] : value.styles.filter((s) => s !== style)
    // At least one: the last can't be taken out.
    if (styles.length) save({ styles })
  }

  function move(style: VisualStyle, by: number) {
    const at = value.styles.indexOf(style)
    const to = at + by
    if (at < 0 || to < 0 || to >= value.styles.length) return
    const styles = [...value.styles]
    styles.splice(at, 1)
    styles.splice(to, 0, style)
    save({ styles })
  }

  function setLook(style: VisualStyle, change: Partial<Look>) {
    const look = { ...lookOf(value, style), ...change }
    const looks = { ...value.looks }
    if (look.intensity === DEFAULT_LOOK.intensity && look.colors === DEFAULT_LOOK.colors) delete looks[style]
    else looks[style] = look
    save({ looks })
  }

  // The open style, moving to the made-up song.
  const openLook = $derived(open ? lookOf(value, open) : DEFAULT_LOOK)
  const lookKey = $derived(`${openLook.intensity}|${openLook.colors}`)
  const openMilk = $derived(open !== null && isMilkStyle(open))
  // A preset's preview: its own sealed frame, fed the made-up song.
  $effect(() => {
    const style = open
    const element = previewFrame
    const gain = openLook.intensity
    if (!style || !element || !isMilkStyle(style)) return
    const visual = new MilkVisual(element)
    const name = addedName(style)
    if (name === null) visual.show(milkId(style))
    else presetText(milkBase, name).then((text) => visual.show(milkId(style), text), () => {})
    const start = performance.now()
    const timer = setInterval(() => {
      const at = (performance.now() - start) / 1000
      visual.hear(fakePcm(at), gain, fakeSound(at))
    }, 33)
    return () => {
      clearInterval(timer)
      visual.close()
    }
  })
  $effect(() => {
    const style = open
    const canvas = previewCanvas
    void lookKey
    if (!style || !canvas || isMilkStyle(style)) return
    let preview: Preview
    try {
      preview = new Preview(canvas, style, openLook)
    } catch {
      return
    }
    const start = performance.now()
    let raf = 0
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame)
      preview.draw(now - start)
    }
    raf = requestAnimationFrame(frame)
    return () => {
      cancelAnimationFrame(raf)
      preview.close()
    }
  })
</script>

<div class="visuals">
  <div class="row">
    <label>
      {t('ve.turns')}
      <select value={value.change} onchange={(e) => save({ change: e.currentTarget.value as Visuals['change'] })}>
        <option value="song">{t('ve.song')}</option>
        <option value="time">{t('ve.time')}</option>
        <option value="never">{t('ve.never')}</option>
      </select>
    </label>
    <label class="check">
      <input type="checkbox" checked={value.shuffle ?? false} onchange={(e) => save({ shuffle: e.currentTarget.checked })} />
      {t('ve.shuffle')}
    </label>
    {#if value.change === 'time'}
      <label>
        {t('ve.every', { n: value.every_secs })}
        <input
          type="range"
          min="5"
          max="600"
          step="5"
          value={value.every_secs}
          onchange={(e) => save({ every_secs: Number(e.currentTarget.value) })}
        />
      </label>
    {/if}
  </div>
  <p class="small muted">
    {t('ve.note')}
  </p>

  {#snippet tile(style: VisualStyle, name: string, milk: boolean)}
    {@const at = value.styles.indexOf(style)}
    <div class="tile" class:on={at >= 0} class:open={open === style}>
      <button class="pick" onclick={() => (open = open === style ? null : style)}>
        {#if thumbs[style]}
          <img src={thumbs[style]} alt="" loading="lazy" />
        {:else}
          <div class="blank"></div>
        {/if}
        <span class="name">{name}</span>
        {#if milk}<span class="badge">MilkDrop</span>{/if}
        {#if at >= 0}<span class="number">{at + 1}</span>{/if}
      </button>
      <label class="check small">
        <input type="checkbox" checked={at >= 0} onchange={(e) => toggle(style, e.currentTarget.checked)} />
        {t('ve.rotation')}
      </label>
    </div>
  {/snippet}

  <div class="gallery">
    {#each STYLES as info (info.style)}
      {@render tile(info.style, info.name, false)}
    {/each}
  </div>

  <h3 class="part">{t('ve.milk_title')}</h3>
  <p class="small muted">{t('ve.milk_intro')}</p>
  <label class="blend">
    {(value.blend_secs ?? 2.5) === 0 ? t('ve.blend_cut') : t('ve.blend', { n: value.blend_secs ?? 2.5 })}
    <input
      type="range"
      min="0"
      max="10"
      step="0.5"
      value={value.blend_secs ?? 2.5}
      onchange={(e) => save({ blend_secs: Number(e.currentTarget.value) })}
    />
  </label>
  <div class="gallery">
    {#each MILK_STYLES as info (info.style)}
      {@render tile(info.style, info.name, true)}
    {/each}
  </div>

  <h3 class="part">{t('ve.milk_added', { n: added.length })}</h3>
  {#if !onNode}
    <p class="small muted">{t('ve.milk_add_note')}</p>
    <div class="row">
      <label class="upload pill">
        {uploading ? t('ve.milk_uploading', { name: uploading }) : t('ve.milk_upload')}
        <input
          type="file"
          accept=".milk,.zip"
          multiple
          disabled={!!uploading}
          onchange={(e) => {
            void upload(e.currentTarget.files)
            e.currentTarget.value = ''
          }}
        />
      </label>
    </div>
    {#if uploadNote}<p class="small">{uploadNote}</p>{/if}
    {#if uploadError}<p class="small error">{uploadError}</p>{/if}
  {/if}
  {#if addedFailed}
    <p class="small error">{t('ve.milk_list_failed')}</p>
  {:else if added.length}
    {#if groupCounts.size}
      <nav class="groups" aria-label={t('ve.milk_group_name')}>
        <div class="trail">
          <button class="chip" class:on={group === ''} onclick={() => showGroup('')}>
            {t('ve.milk_all', { n: added.length })}
          </button>
          {#each trail as step (step.path)}
            <span class="muted">/</span>
            <button class="chip" class:on={group === step.path} onclick={() => showGroup(step.path)}>
              {step.part} ({groupCounts.get(step.path) ?? 0})
            </button>
          {/each}
          {#if group === LOOSE}
            <span class="muted">/</span>
            <button class="chip on">{t('ve.milk_loose', { n: loose })}</button>
          {/if}
        </div>
        {#if childGroups.length || (group === '' && loose)}
          <div class="chips">
            {#each childGroups as path (path)}
              <button class="chip" onclick={() => showGroup(path)}>{lastPart(path)} ({groupCounts.get(path) ?? 0})</button>
            {/each}
            {#if group === '' && loose}
              <button class="chip" onclick={() => showGroup(LOOSE)}>{t('ve.milk_loose', { n: loose })}</button>
            {/if}
          </div>
        {/if}
        {#if inGroup && !onNode}
          <div class="row">
            <button class="pill" onclick={renameGroup}>{t('ve.milk_group_rename')}</button>
            <button class="pill danger" onclick={removeGroup}>{t('ve.milk_group_remove')}</button>
          </div>
          <p class="small muted">{t('ve.milk_into_group', { group })}</p>
        {/if}
      </nav>
    {/if}
    {#if groupError}<p class="small error">{groupError}</p>{/if}
    <div class="row">
      <input type="search" placeholder={t('ve.milk_filter')} bind:value={filter} oninput={() => (showing = PAGE)} />
      <button class="pill" onclick={() => allMatching(true)}>{t('ve.milk_all_in', { n: matching.length })}</button>
      <button class="pill" onclick={() => allMatching(false)}>{t('ve.milk_all_out')}</button>
    </div>
    {#if !onNode && matching.length}
      <div class="row move">
        <input list="milk-groups" placeholder={t('ve.milk_group_name')} bind:value={moveTo} />
        <button class="pill" disabled={!moveTo.trim()} onclick={() => moveInto(matching.map((a) => a.name))}>
          {t('ve.milk_move_these', { n: matching.length })}
        </button>
      </div>
      <datalist id="milk-groups">
        {#each allGroups as path (path)}<option value={path}></option>{/each}
      </datalist>
    {/if}
    <p class="small muted">{t('ve.milk_in_rotation', { n: inRotation })}</p>
    <div class="gallery">
      {#each shownAdded as preset (preset.name)}
        {@render tile(addedStyle(preset.name), preset.name, false)}
      {/each}
    </div>
    {#if matching.length > showing}
      <button class="pill more" onclick={() => (showing += PAGE)}>
        {t('ve.milk_more', { n: matching.length - showing })}
      </button>
    {/if}
  {/if}

  {#if open}
    {@const info = infoFor(open)}
    {@const at = value.styles.indexOf(open)}
    <section class="detail">
      <!-- A fresh canvas each time: one can't go from 2D to WebGL drawing. -->
      {#if openMilk}
        {#key open}
          <iframe
            bind:this={previewFrame}
            class="preview"
            src="/milkdrop.html"
            sandbox="allow-scripts"
            title={t('stage.milkdrop')}
          ></iframe>
        {/key}
      {:else}
        {#key `${open}|${lookKey}`}<canvas bind:this={previewCanvas} width="640" height="360"></canvas>{/key}
      {/if}
      <div class="settings">
        <h3>{info?.name}</h3>
        <p class="small muted">{info?.about}</p>
        {#if info?.chip && !info.milk}
          <p class="small muted">
            {t('ve.chip')}
          </p>
        {/if}
        <label class="check">
          <input type="checkbox" checked={at >= 0} onchange={(e) => toggle(open!, e.currentTarget.checked)} />
          {at >= 0 ? t('ve.rotation_n', { n: at + 1 }) : t('ve.rotation')}
        </label>
        {#if at >= 0 && value.styles.length > 1}
          <div class="moves">
            <button class="pill" disabled={at === 0} onclick={() => move(open!, -1)}>{t('ve.earlier')}</button>
            <button class="pill" disabled={at === value.styles.length - 1} onclick={() => move(open!, 1)}>{t('ve.later')}</button>
          </div>
        {/if}
        <label>
          {t('ve.strength', { pct: Math.round(openLook.intensity * 100) })}
          <input
            type="range"
            min="0.25"
            max="3"
            step="0.05"
            value={openLook.intensity}
            onchange={(e) => setLook(open!, { intensity: Number(e.currentTarget.value) })}
          />
        </label>
        {#if open !== 'spectrogram' && open !== 'vu' && !openMilk}
          <label>
            {t('ve.colors')}
            <select value={openLook.colors} onchange={(e) => setLook(open!, { colors: e.currentTarget.value as Look['colors'] })}>
              <option value="default">{t('ve.own')}</option>
              <option value="rainbow">{t('ve.rainbow')}</option>
            </select>
          </label>
        {/if}
        {#if open.startsWith(ADDED)}
          {@const kept = added.find((a) => a.name === addedName(open!))?.group ?? ''}
          <p class="small muted">{kept ? t('ve.milk_in_group', { group: kept }) : t('ve.milk_no_group')}</p>
          {#if !onNode}
            <div class="row move">
              <input list="milk-groups" placeholder={t('ve.milk_group_name')} bind:value={moveTo} />
              <button class="pill" disabled={!moveTo.trim()} onclick={() => moveInto([addedName(open!) ?? ''])}>
                {t('ve.milk_move')}
              </button>
            </div>
            <button class="pill danger" onclick={() => removeAdded(open!)}>{t('ve.milk_remove')}</button>
          {/if}
        {/if}
        <button onclick={() => (open = null)}>{t('common.close')}</button>
      </div>
    </section>
  {/if}
</div>

<style>
  .visuals {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  label.check {
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }

  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 12px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .pick {
    position: relative;
    display: block;
    padding: 0;
    border: 2px solid transparent;
    border-radius: 10px;
    overflow: hidden;
    background: #000;
    aspect-ratio: 16 / 9;
  }

  .tile.on .pick {
    border-color: var(--accent);
  }

  .tile.open .pick {
    outline: 2px solid var(--text);
    outline-offset: 2px;
  }

  .pick img,
  .blank {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .tile:not(.on) img {
    opacity: 0.55;
  }

  .name {
    position: absolute;
    left: 6px;
    bottom: 4px;
    color: #fff;
    font-size: 0.8125rem;
    font-weight: 600;
    text-shadow: 0 1px 3px #000;
  }

  .badge {
    position: absolute;
    top: 4px;
    left: 4px;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(0, 0, 0, 0.6);
    color: #fff;
    font-size: 0.6875rem;
    font-weight: 600;
  }

  .blend {
    max-width: 360px;
  }

  .part {
    margin: 10px 0 0;
  }

  .upload {
    cursor: pointer;
  }

  .upload input {
    display: none;
  }

  .more {
    align-self: flex-start;
  }

  .groups {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .trail {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .groups .chip.on {
    border-color: var(--accent);
    box-shadow: var(--glow);
  }

  .move {
    align-items: center;
    gap: 8px;
  }

  .move input {
    min-width: 0;
    flex: 0 1 260px;
  }

  .detail iframe.preview {
    width: 100%;
    aspect-ratio: 16 / 9;
    border: 0;
    border-radius: 8px;
    background: #000;
  }

  .number {
    position: absolute;
    top: 4px;
    right: 4px;
    min-width: 22px;
    height: 22px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--on-accent, #fff);
    font-size: 0.75rem;
    font-weight: 700;
    line-height: 22px;
    text-align: center;
  }

  .detail {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
    gap: 16px;
    padding: 12px;
    border-radius: 12px;
    background: var(--surface-2);
  }

  .detail canvas {
    width: 100%;
    aspect-ratio: 16 / 9;
    border-radius: 8px;
    background: #000;
  }

  .settings {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .settings h3 {
    margin: 0;
  }

  .settings p {
    margin: 0;
  }

  .moves {
    display: flex;
    gap: 6px;
  }

  @media (max-width: 640px) {
    .detail {
      grid-template-columns: 1fr;
    }
  }
</style>
