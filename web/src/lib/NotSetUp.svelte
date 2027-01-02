<script lang="ts">
  // The main page of a DJINN nobody has set up: there's no account to sign in
  // with yet, so it says so and shows the way to the first-start page.
  import { onMount } from 'svelte'
  import { api } from './api'
  import { t } from './i18n.svelte'

  type Status = Awaited<ReturnType<typeof api.bootstrapStatus>>
  let { status }: { status: Status } = $props()

  /** On the box's own screen (the kiosk opens /screen). */
  const onScreen = new URLSearchParams(location.search).has('screen')
  // svelte-ignore state_referenced_locally
  let live = $state<Status>(status)
  const setupUrl = $derived(`${(live.address ?? location.origin).replace(/\/+$/, '')}/setup`)
  /** No network yet: the only address is this box's own, no use to a phone. */
  const waiting = $derived(onScreen && /\/\/(127\.|localhost)/.test(setupUrl))

  // A box's own screen usually has no mouse: the pointer shows only after a
  // real move, and goes again. Browsers also send moves with nothing moved.
  let pointer = $state(false)
  let last: { x: number; y: number } | null = null
  let hide: ReturnType<typeof setTimeout> | undefined
  function moved(e: MouseEvent) {
    const real = last !== null && (last.x !== e.screenX || last.y !== e.screenY)
    last = { x: e.screenX, y: e.screenY }
    if (!real) return
    pointer = true
    clearTimeout(hide)
    hide = setTimeout(() => (pointer = false), 3000)
  }
  $effect(() => {
    document.documentElement.classList.toggle('no-pointer', onScreen && !pointer)
    return () => document.documentElement.classList.remove('no-pointer')
  })

  onMount(() => {
    // Set up from a phone: move on when it's done.
    const timer = setInterval(async () => {
      try {
        const node = await fetch('/api/node/status')
        if (node.ok && node.headers.get('content-type')?.includes('json')) {
          location.replace(onScreen ? '/node?screen=1' : '/node')
          return
        }
        live = await api.bootstrapStatus()
        if (!live.needed) location.replace(onScreen ? '/tv' : '/')
      } catch {
        // Restarting; the next look finds out.
      }
    }, 3000)
    return () => {
      clearInterval(timer)
      clearTimeout(hide)
    }
  })
</script>

<svelte:window onmousemove={moved} />

<div class="card notice">
  <h1>{t('ns2.title')}</h1>
  {#if live.open && waiting}
    <p class="muted"><span class="spinner" aria-hidden="true"></span> {t('ns2.waiting')}</p>
  {:else if live.open}
    <p class="muted">{t('ns2.scan')}</p>
    <!-- The address is in the link so a new one draws a new code. -->
    <img src="/api/auth/bootstrap/qr.svg?v={encodeURIComponent(setupUrl)}" alt={t('ns2.qr', { url: setupUrl })} />
    <p><a href={onScreen ? '/setup?screen=1' : '/setup'}>{setupUrl}</a></p>
    {#if live.mains?.length}
      <p class="muted">{t('ns2.found', { name: live.mains[0].name })}</p>
    {/if}
  {:else}
    <p class="muted">{t('ns2.link')}</p>
  {/if}
</div>

<style>
  :global(html.no-pointer, html.no-pointer *) {
    cursor: none !important;
  }

  .notice p {
    margin: 10px 0;
  }

  .notice {
    text-align: center;
  }

  img {
    display: block;
    width: min(240px, 60vw, 30vh);
    margin: 12px auto;
    border-radius: 12px;
    background: #fff;
    padding: 12px;
  }
</style>
