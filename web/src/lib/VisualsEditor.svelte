<script lang="ts">
  // Picks the visualizers a node screen takes turns with, and how each one
  // looks: a gallery of thumbnails, and a style's settings with a live
  // preview when one is opened. For the house (Admin > Visualizers) and for
  // a node of its own (its screen settings). MilkDrop presets are listed
  // apart: DJINN's own, then the added ones installed (a node's page lists
  // Main's through the node). The MilkDrop library (Admin's second tab) is
  // every preset added, kept in groups (a pack and its folders) and browsed
  // one group at a time, from which presets are installed.
  import { t } from './i18n.svelte'
  import { onMount, tick } from 'svelte'
  import {
    GUST_EVERY,
    GUST_STRENGTH_LEAST,
    GUST_STRENGTH_MOST,
    isMilkStyle,
    LIGHTNINGS,
    type Lightning,
    type VisualStyle,
  } from './nodeVisual'
  import {
    ADDED,
    addedName,
    forgetTextures,
    milkId,
    MilkVisual,
    presetText,
    texturesFor,
    texturesMissing,
    texturesUsed,
  } from './milkVisual'
  import { installMilk, milkInstalls, reloadHouseVisuals } from './houseVisuals.svelte'
  import { toast } from './state.svelte'
  import {
    DEFAULT_LOOK,
    fakePcm,
    fakeSound,
    lookOf,
    MILK_STYLES,
    Preview,
    STYLES,
    cancelThumbnail,
    forgetAddedThumbnails,
    styleInfo,
    thumbnail,
    type Look,
    type StyleInfo,
    type Visuals,
  } from './visuals'

  let {
    value,
    onchange,
    part,
  }: {
    value: Visuals
    onchange: (visuals: Visuals) => void
    /** Only DJINN's styles and the rotation's settings, or only the added
     * MilkDrop presets (Admin's two tabs); both on a node's page. */
    part?: 'styles' | 'milk'
  } = $props()
  const showStyles = $derived(part !== 'milk')
  const showMilk = $derived(part !== 'styles')

  /** On a node's own page, which lists Main's presets through the node and
   * can't add any. */
  const onNode = location.pathname.startsWith('/node')
  const milkBase = onNode ? '/api/node/milkdrop' : '/api/visuals/milkdrop'

  /** Thumbnails by style: a picture's address, '' while it's being drawn,
   * `NO_THUMB` for a preset that won't draw; missing until it's on screen. */
  let thumbs = $state<Record<string, string>>({})
  const NO_THUMB = 'none'
  /** Added presets whose rows are on screen (or nearly). */
  const onScreen = new Set<string>()
  /** The style whose settings are open. */
  let open = $state<VisualStyle | null>(null)
  let previewCanvas = $state<HTMLCanvasElement | null>(null)
  let previewFrame = $state<HTMLIFrameElement | null>(null)

  /** Added presets shown at a time. */
  const PAGE = 60
  /** Presets an admin added, by name, with the group each is kept in. */
  let added = $state<
    { name: string; group: string; bytes: number; thumb?: number; no_thumb?: boolean; installed?: boolean }[]
  >([])
  /** The installed ones (a node's page lists only those). */
  const installed = $derived(added.filter((a) => a.installed))
  /** Textures kept on Main, for the library. */
  let textures = $state<{ name: string; bytes: number }[]>([])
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
    if (showStyles) {
      for (const { style } of [...STYLES, ...MILK_STYLES]) {
        void thumbnail(style).then((url) => (thumbs[style] = url ?? ''))
      }
    }
    if (showMilk && !onNode) void loadTextures()
  })
  // Listed again when presets are installed or taken off (on either tab).
  $effect(() => {
    void milkInstalls.changed
    void loadAdded()
  })

  async function loadTextures() {
    try {
      const res = await fetch(`${milkBase}-textures`)
      if (res.ok) textures = await res.json()
    } catch {
      // Shown as none.
    }
  }

  async function loadAdded() {
    try {
      // The styles tab needs only the installed ones.
      const res = await fetch(showMilk || onNode ? milkBase : `${milkBase}?installed=true`)
      if (!res.ok) throw new Error(String(res.status))
      added = await res.json()
      addedFailed = false
      // Rows still on screen get their (perhaps new) pictures.
      for (const name of onScreen) want(name)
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
  /** Each group's groups, by name ('' for the top). */
  const children = $derived.by(() => {
    const byParent = new Map<string, string[]>()
    for (const path of groupCounts.keys()) {
      const parent = path.split('/').slice(0, -1).join('/')
      byParent.set(parent, [...(byParent.get(parent) ?? []), path])
    }
    const byName = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true })
    for (const list of byParent.values()) list.sort(byName)
    return byParent
  })
  /** The tree's open groups. */
  let expanded = $state<Record<string, boolean>>({})
  let listEl = $state<HTMLElement | null>(null)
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
    // The tree opens down to it, and one level into it.
    if (path !== LOOSE) {
      const parts = path ? path.split('/') : []
      for (let i = 1; i <= parts.length; i++) expanded[parts.slice(0, i).join('/')] = true
    }
  }

  /** Up and down step through the list with the preview following; Enter
   * installs. */
  async function stepList(e: KeyboardEvent) {
    const at = shownAdded.findIndex((a) => addedStyle(a.name) === open)
    if (e.key === 'Enter' && at >= 0) {
      e.preventDefault()
      void install([shownAdded[at].name])
      return
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
    e.preventDefault()
    const down = e.key === 'ArrowDown'
    if (down && at === shownAdded.length - 1 && matching.length > showing) showing += PAGE
    const next = down ? Math.min(at + 1, matching.length - 1) : Math.max(at - 1, 0)
    const preset = matching[next]
    if (!preset) return
    open = addedStyle(preset.name)
    await tick()
    listEl?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }
  const lastPart = (path: string) => path.split('/').pop() ?? path
  const shownAdded = $derived(matching.slice(0, showing))

  // Thumbnails of the added presets whose rows are on screen: the one Main
  // keeps, else drawn here (the latest first) and handed to Main to keep; a
  // node's page only draws them. Rows scrolled away or left with their group
  // are called off before they're drawn.
  function want(name: string) {
    onScreen.add(name)
    const style = addedStyle(name)
    if (style in thumbs) return
    const preset = added.find((a) => a.name === name)
    if (!preset) return
    const address = `${milkBase}/${encodeURIComponent(name)}`
    if (preset.thumb && !onNode) {
      thumbs[style] = `${address}/thumb?t=${preset.thumb}`
      return
    }
    if (preset.no_thumb && !onNode) {
      thumbs[style] = NO_THUMB
      return
    }
    thumbs[style] = ''
    presetText(milkBase, name)
      .then(async (text) => (onScreen.has(name) ? thumbnail(style, text, await texturesFor(milkBase, text)) : null))
      .then(
        (url) => {
          if (url === null) {
            if (thumbs[style] === '') delete thumbs[style]
            return
          }
          thumbs[style] = url || NO_THUMB
          if (!onNode) void keepThumb(address, url)
        },
        () => {
          if (thumbs[style] === '') delete thumbs[style]
        },
      )
  }

  function unwant(name: string) {
    onScreen.delete(name)
    if (thumbs[addedStyle(name)] === '') cancelThumbnail(addedStyle(name))
  }

  /** Tells `want` and `unwant` when a preset's row comes near the screen or
   * goes. */
  function whenSeen(row: HTMLElement, name: string) {
    const observer = new IntersectionObserver(([entry]) => (entry.isIntersecting ? want(name) : unwant(name)), {
      root: row.closest('.list'),
      rootMargin: '150px 0px',
    })
    observer.observe(row)
    return {
      destroy() {
        observer.disconnect()
        unwant(name)
      },
    }
  }

  /** Hands a drawn thumbnail to Main to keep ('' for a preset that won't
   * draw, so it isn't tried again). */
  async function keepThumb(address: string, url: string) {
    try {
      // Decoded here: the page's rules don't let it fetch data: addresses.
      const base64 = url ? url.slice(url.indexOf(',') + 1) : ''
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
    let pictures = 0
    for (const file of Array.from(files)) {
      uploading = file.name
      try {
        const into = inGroup ? `&group=${encodeURIComponent(group)}` : ''
        const res = await fetch(`${milkBase}?name=${encodeURIComponent(file.name)}${into}`, { method: 'POST', body: file })
        const data = await res.json().catch(() => null)
        if (!res.ok) throw new Error(data?.error ?? t('api.failed', { status: res.status }))
        count += data.added + data.replaced
        skipped += data.skipped
        pictures += data.textures ?? 0
      } catch (e) {
        uploadError = `${file.name}: ${e instanceof Error ? e.message : String(e)}`
      }
    }
    uploading = ''
    uploadNote =
      t('ve.milk_uploaded', { n: count }) +
      (pictures ? ` ${t('ve.milk_textures_uploaded', { n: pictures })}` : '') +
      (skipped ? ` ${t('ve.milk_skipped', { n: skipped })}` : '')
    // Changed presets draw anew, and with new textures.
    if (pictures) {
      forgetTextures()
      forgetAddedThumbnails()
      await loadTextures()
    }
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
    // Taken out of the rotation on Main too.
    await reloadHouseVisuals()
    milkInstalls.changed++
  }

  /** Installs presets, saying so when they already were. */
  async function install(names: string[]) {
    const report = await installMilk(names, true)
    if (!report) return
    if (names.length === 1) {
      toast(report.changed.length ? t('ve.milk_installed_now', { name: names[0] }) : t('ve.milk_already', { name: names[0] }))
    } else {
      toast(t('ve.milk_installed_some', { n: report.changed.length, already: report.already.length }))
    }
  }

  /** Takes an added preset off the installed list (and out of the
   * rotation); it stays in the library. */
  async function uninstall(style: VisualStyle) {
    const name = addedName(style)
    if (name === null || !confirm(t('ve.milk_uninstall_q', { name }))) return
    if (await installMilk([name], false)) open = null
  }

  async function removeTextures() {
    if (!confirm(t('ve.milk_textures_remove_q', { n: textures.length }))) return
    const res = await fetch(`${milkBase}-textures`, { method: 'DELETE' })
    if (!res.ok) {
      uploadError = t('api.failed', { status: res.status })
      return
    }
    forgetTextures()
    forgetAddedThumbnails()
    for (const style of Object.keys(thumbs)) if (style.startsWith(ADDED)) delete thumbs[style]
    await loadTextures()
    await loadAdded()
  }

  /** The open added preset's textures: the ones it draws with, and ones
   * there are none of. */
  let openTextures = $state<{ used: string[]; missing: string[] }>({ used: [], missing: [] })
  $effect(() => {
    const name = open ? addedName(open) : null
    openTextures = { used: [], missing: [] }
    if (name === null) return
    let current = true
    presetText(milkBase, name).then(
      async (text) => {
        const used = texturesUsed(text)
        const missing = used.length ? await texturesMissing(milkBase, text) : []
        if (current) openTextures = { used, missing }
      },
      () => {},
    )
    return () => {
      current = false
    }
  })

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
    showGroup(group.split('/').slice(0, -1).join('/'))
    await reloadHouseVisuals()
    milkInstalls.changed++
  }

  const installedCount = $derived(added.filter((a) => a.installed).length)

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
    if ((look.lightning ?? 'hard') === 'hard') delete look.lightning
    if ((look.gusts ?? 1) === 1) delete look.gusts
    if ((look.gust_strength ?? 1) === 1) delete look.gust_strength
    const plain =
      look.intensity === DEFAULT_LOOK.intensity &&
      look.colors === DEFAULT_LOOK.colors &&
      !look.lightning &&
      look.gusts === undefined &&
      look.gust_strength === undefined
    if (plain) delete looks[style]
    else looks[style] = look
    save({ looks })
  }

  // The open style, moving to the made-up song.
  const openLook = $derived(open ? lookOf(value, open) : DEFAULT_LOOK)
  const lookKey = $derived(
    `${openLook.intensity}|${openLook.colors}|${openLook.lightning ?? 'hard'}|${openLook.gusts ?? 1}|${openLook.gust_strength ?? 1}`,
  )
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
    else
      presetText(milkBase, name).then(
        async (text) => visual.show(milkId(style), text, 0, await texturesFor(milkBase, text)),
        () => {},
      )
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
  {#if showStyles}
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
        {#if thumbs[style] === NO_THUMB}
          <span class="blank none">{t('ve.milk_no_preview')}</span>
        {:else if thumbs[style]}
          <img src={thumbs[style]} alt="" loading="lazy" />
        {:else}
          <div class="blank" class:drawing={thumbs[style] === ''}></div>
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

  <h3 class="part">{t('ve.milk_installed', { n: installed.length })}</h3>
  <p class="small muted">{onNode ? t('ve.milk_installed_node') : t('ve.milk_installed_intro')}</p>
  {#if addedFailed}
    <p class="small error">{t('ve.milk_list_failed')}</p>
  {:else if installed.length}
    <div class="gallery">
      {#each installed as preset (preset.name)}
        <div class="seen" use:whenSeen={preset.name}>
          {@render tile(addedStyle(preset.name), preset.name, true)}
        </div>
      {/each}
    </div>
  {/if}

  {/if}
  {#if showMilk}
  <h3 class="part">{t('ve.milk_added', { n: added.length })}</h3>
  {#if !onNode}
    <p class="small muted">{t('ve.milk_add_note')}</p>
    <div class="row">
      <label class="upload pill">
        {uploading ? t('ve.milk_uploading', { name: uploading }) : t('ve.milk_upload')}
        <input
          type="file"
          accept=".milk,.zip,.jpg,.jpeg,.png,.bmp,.tga,.gif,.webp"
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
    <div class="row textures">
      <span class="small muted">{t('ve.milk_textures', { n: textures.length })}</span>
      {#if textures.length}
        <button class="pill danger" onclick={removeTextures}>{t('ve.milk_textures_remove')}</button>
      {/if}
    </div>
  {/if}
  {#if addedFailed}
    <p class="small error">{t('ve.milk_list_failed')}</p>
  {:else if added.length}
    {#if groupError}<p class="small error">{groupError}</p>{/if}
    <div class="browser">
      <nav class="tree" aria-label={t('ve.milk_groups')}>
        <button class="branch" class:on={group === ''} onclick={() => showGroup('')}>
          {t('ve.milk_all', { n: added.length })}
        </button>
        {@render branches('', 1)}
        {#if loose}
          <button class="branch" class:on={group === LOOSE} onclick={() => showGroup(LOOSE)}>
            {t('ve.milk_loose', { n: loose })}
          </button>
        {/if}
      </nav>

      <div class="presets">
        {#if inGroup && !onNode}
          <div class="row group-head">
            <strong>{lastPart(group)}</strong>
            <button class="pill" onclick={renameGroup}>{t('ve.milk_group_rename')}</button>
            <button class="pill danger" onclick={removeGroup}>{t('ve.milk_group_remove')}</button>
          </div>
          <p class="small muted">{t('ve.milk_into_group', { group })}</p>
        {/if}
        <input type="search" placeholder={t('ve.milk_filter')} bind:value={filter} oninput={() => (showing = PAGE)} />
        {#if !onNode && matching.length}
          <div class="row">
            <button class="pill" onclick={() => install(matching.map((a) => a.name))}>
              {t('ve.milk_install_these', { n: matching.length })}
            </button>
          </div>
        {/if}
        {#if !onNode && matching.length}
          <div class="row move">
            <input list="milk-groups" placeholder={t('ve.milk_group_name')} bind:value={moveTo} />
            <button class="pill" disabled={!moveTo.trim()} onclick={() => moveInto(matching.map((a) => a.name))}>
              {t('ve.milk_move_these', { n: matching.length })}
            </button>
          </div>
        {/if}
        <p class="small muted">{t('ve.milk_installed_count', { n: installedCount })}</p>
        <div class="list" role="listbox" tabindex="0" aria-label={t('ve.milk_added', { n: matching.length })} bind:this={listEl} onkeydown={stepList}>
          {#each shownAdded as preset (preset.name)}
            {@const style = addedStyle(preset.name)}
            <button
              class="preset"
              class:on={preset.installed}
              role="option"
              aria-selected={open === style}
              tabindex="-1"
              onclick={() => (open = style)}
              use:whenSeen={preset.name}
            >
              {#if thumbs[style] === NO_THUMB}
                <span class="blank none">{t('ve.milk_no_preview')}</span>
              {:else if thumbs[style]}
                <img src={thumbs[style]} alt="" />
              {:else}
                <span class="blank" class:drawing={thumbs[style] === ''}></span>
              {/if}
              <span class="label">
                <span class="title">{preset.name}</span>
                {#if group === '' && preset.group}<span class="small muted">{preset.group}</span>{/if}
              </span>
              {#if preset.installed}<span class="installed">{t('ve.milk_is_installed')}</span>{/if}
            </button>
          {/each}
        </div>
        {#if matching.length > showing}
          <button class="pill more" onclick={() => (showing += PAGE)}>
            {t('ve.milk_more', { n: matching.length - showing })}
          </button>
        {/if}
      </div>

      <aside class="side">
        {#if open && open.startsWith(ADDED)}
          {@render details(open, true)}
        {:else}
          <div class="empty">
            <p class="small muted">{t('ve.milk_pick')}</p>
          </div>
        {/if}
      </aside>
    </div>
    <datalist id="milk-groups">
      {#each allGroups as path (path)}<option value={path}></option>{/each}
    </datalist>
  {/if}

  {/if}
  {#if showStyles && !showMilk}
  {#if open}
    <section class="detail">{@render details(open, false)}</section>
  {/if}
  {/if}

  {#snippet branches(parent: string, depth: number)}
    {#each children.get(parent) ?? [] as path (path)}
      {@const kids = children.has(path)}
      <div class="branch-row" style:padding-left="{(depth - 1) * 14}px">
        {#if kids}
          <button
            class="twist"
            aria-expanded={!!expanded[path]}
            aria-label={lastPart(path)}
            onclick={() => (expanded[path] = !expanded[path])}>{expanded[path] ? '▾' : '▸'}</button
          >
        {:else}
          <span class="twist"></span>
        {/if}
        <button class="branch" class:on={group === path} onclick={() => showGroup(path)}>
          {lastPart(path)} <span class="count">{groupCounts.get(path) ?? 0}</span>
        </button>
      </div>
      {#if kids && expanded[path]}{@render branches(path, depth + 1)}{/if}
    {/each}
  {/snippet}

  {#snippet details(style: VisualStyle, side: boolean)}
    {@const info = infoFor(style)}
    {@const at = value.styles.indexOf(style)}
    <!-- A fresh canvas each time: one can't go from 2D to WebGL drawing. -->
    {#if openMilk}
      {#key style}
        <iframe
          bind:this={previewFrame}
          class="preview"
          src="/milkdrop.html"
          sandbox="allow-scripts"
          title={t('stage.milkdrop')}
        ></iframe>
      {/key}
    {:else}
      {#key `${style}|${lookKey}`}<canvas bind:this={previewCanvas} width="640" height="360"></canvas>{/key}
    {/if}
    <div class="settings">
      <h3>{info?.name}</h3>
      {#if side}
        {@const preset = added.find((a) => a.name === addedName(style))}
        {@const kept = preset?.group ?? ''}
        <p class="small muted">{kept ? t('ve.milk_in_group', { group: kept }) : t('ve.milk_no_group')}</p>
        {#if !onNode}
          <button class="pill" class:primary={!preset?.installed} onclick={() => install([addedName(style) ?? ''])}>
            {preset?.installed ? `✓ ${t('ve.milk_is_installed')}` : t('ve.milk_install')}
          </button>
          <p class="small muted">{preset?.installed ? t('ve.milk_installed_where') : t('ve.milk_install_note')}</p>
        {/if}
      {:else}
        <p class="small muted">{info?.about}</p>
        {#if info?.chip && !info.milk}
          <p class="small muted">
            {t('ve.chip')}
          </p>
        {/if}
        <label class="check">
          <input type="checkbox" checked={at >= 0} onchange={(e) => toggle(style, e.currentTarget.checked)} />
          {at >= 0 ? t('ve.rotation_n', { n: at + 1 }) : t('ve.rotation')}
        </label>
      {/if}
      {#if !side && at >= 0 && value.styles.length > 1}
        <div class="moves">
          <button class="pill" disabled={at === 0} onclick={() => move(style, -1)}>{t('ve.earlier')}</button>
          <button class="pill" disabled={at === value.styles.length - 1} onclick={() => move(style, 1)}>{t('ve.later')}</button>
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
          onchange={(e) => setLook(style, { intensity: Number(e.currentTarget.value) })}
        />
      </label>
      {#if openTextures.used.length}
        <p class="small muted">{t('ve.milk_textures_used', { names: openTextures.used.join(', ') })}</p>
        {#if openTextures.missing.length}
          <p class="small warn">{t('ve.milk_textures_missing', { names: openTextures.missing.join(', ') })}</p>
        {/if}
      {/if}
      {#if style !== 'spectrogram' && style !== 'vu' && !openMilk}
        <label>
          {t('ve.colors')}
          <select value={openLook.colors} onchange={(e) => setLook(style, { colors: e.currentTarget.value as Look['colors'] })}>
            <option value="default">{t('ve.own')}</option>
            <option value="rainbow">{t('ve.rainbow')}</option>
          </select>
        </label>
      {/if}
      {#if style === 'rain'}
        <label>
          {t('visual.lightning')}
          <select
            value={openLook.lightning ?? 'hard'}
            onchange={(e) => setLook(style, { lightning: e.currentTarget.value as Lightning })}
          >
            {#each LIGHTNINGS as often (often)}
              <option value={often}>{t(`visual.lightning_${often}`)}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if style === 'rain' || style === 'snow'}
        <label>
          {t('visual.gusts')}
          <select
            value={String(openLook.gusts ?? 1)}
            onchange={(e) => setLook(style, { gusts: Number(e.currentTarget.value) })}
          >
            {#each GUST_EVERY as bars (bars)}
              <option value={String(bars)}>{bars === 0 ? t('visual.gusts_off') : t('visual.gusts_every', { n: bars })}</option>
            {/each}
          </select>
        </label>
        {#if (openLook.gusts ?? 1) > 0}
          <label>
            {t('visual.gust_strength', { pct: Math.round((openLook.gust_strength ?? 1) * 100) })}
            <input
              type="range"
              min={GUST_STRENGTH_LEAST}
              max={GUST_STRENGTH_MOST}
              step="0.05"
              value={openLook.gust_strength ?? 1}
              onchange={(e) => setLook(style, { gust_strength: Number(e.currentTarget.value) })}
            />
          </label>
        {/if}
      {/if}
      {#if side && !onNode}
        <div class="row move">
          <input list="milk-groups" placeholder={t('ve.milk_group_name')} bind:value={moveTo} />
          <button class="pill" disabled={!moveTo.trim()} onclick={() => moveInto([addedName(style) ?? ''])}>
            {t('ve.milk_move')}
          </button>
        </div>
        <button class="pill danger" onclick={() => removeAdded(style)}>{t('ve.milk_remove')}</button>
      {/if}
      {#if !side && !onNode && addedName(style) !== null}
        <button class="pill danger" onclick={() => uninstall(style)}>{t('ve.milk_uninstall')}</button>
      {/if}
      {#if !side}<button onclick={() => (open = null)}>{t('common.close')}</button>{/if}
    </div>
  {/snippet}
</div>

<style>
  .visuals {
    display: flex;
    flex-direction: column;
    gap: 10px;
    container-type: inline-size;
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

  /* The added presets: groups, the open group's presets, the preview. */
  .browser {
    display: grid;
    grid-template-columns: minmax(150px, 0.7fr) minmax(0, 1.2fr) minmax(0, 1.4fr);
    gap: 14px;
    align-items: start;
  }

  .tree,
  .list {
    max-height: 70vh;
    overflow: auto;
    border: 1px solid var(--edge);
    border-radius: 10px;
    padding: 6px;
  }

  .tree {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .branch-row {
    display: flex;
    align-items: center;
  }

  .twist {
    flex: none;
    width: 20px;
    min-height: 32px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted, inherit);
    text-align: center;
  }

  .branch {
    flex: 1;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
    min-height: 32px;
    padding: 4px 8px;
    border: 1px solid transparent;
    border-radius: 8px;
    background: none;
    color: var(--text);
    text-align: left;
    overflow-wrap: break-word;
  }

  .branch.on,
  .preset[aria-selected='true'] {
    border-color: var(--accent);
    background: var(--surface-2);
    box-shadow: var(--glow);
  }

  .count {
    flex: none;
    opacity: 0.6;
    font-size: 0.8125rem;
  }

  .presets,
  .side {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .side {
    position: sticky;
    top: 12px;
  }

  .group-head {
    align-items: center;
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .list:focus-visible {
    outline: 2px solid var(--accent);
  }

  .preset {
    /* Rows keep their height; the list scrolls. */
    flex: none;
    position: relative;
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 10px;
    min-height: 0;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 8px;
    background: none;
    color: var(--text);
    text-align: left;
  }

  .preset img,
  .preset .blank {
    flex: none;
    width: 80px;
    aspect-ratio: 16 / 9;
    border-radius: 6px;
    background: #000;
    object-fit: cover;
  }

  .blank.drawing {
    background: linear-gradient(100deg, #000 30%, var(--edge) 50%, #000 70%) 0 0 / 300% 100%;
    animation: drawing 1.4s linear infinite;
  }

  @keyframes drawing {
    to {
      background-position: -150% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .blank.drawing {
      animation: none;
    }
  }

  .blank.none {
    display: grid;
    place-items: center;
    color: #fff;
    opacity: 0.6;
    font-size: 0.6875rem;
    text-align: center;
  }

  .preset:not(.on) img {
    opacity: 0.6;
  }

  .preset .label {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .preset .title {
    overflow-wrap: break-word;
  }

  .preset .installed {
    margin-left: auto;
    flex: none;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--accent);
    color: var(--accent);
    font-size: 0.75rem;
  }

  .seen {
    min-width: 0;
  }

  .warn {
    color: var(--warn, #f5b942);
  }

  .textures {
    align-items: center;
  }

  .side iframe.preview {
    width: 100%;
    aspect-ratio: 16 / 9;
    border: 0;
    border-radius: 8px;
    background: #000;
  }

  .empty {
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    padding: 16px;
    border: 1px dashed var(--edge);
    border-radius: 8px;
    text-align: center;
  }

  @container (max-width: 820px) {
    .browser {
      grid-template-columns: minmax(140px, 0.8fr) minmax(0, 1.2fr);
    }

    .side {
      position: static;
      grid-column: 1 / -1;
      grid-row: 1;
    }
  }

  @container (max-width: 520px) {
    .browser {
      grid-template-columns: 1fr;
    }

    .tree,
    .list {
      max-height: 45vh;
    }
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
