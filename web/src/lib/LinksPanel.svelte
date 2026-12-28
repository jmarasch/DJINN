<script lang="ts">
  import { locale, t } from './i18n.svelte'
  import { onMount } from 'svelte'
  import { api } from './api'
  import { seen } from './nodeInfo'
  import Tabs from './Tabs.svelte'
  import LinkCopies from './LinkCopies.svelte'
  import LinkCopiesSettings from './LinkCopiesSettings.svelte'
  import { toast } from './state.svelte'
  import type { LinkedServer, LinkList } from './types'

  let list = $state<LinkList | null>(null)
  let failed = $state(false)

  async function load() {
    try {
      list = await api.links()
      failed = false
    } catch {
      failed = true
    }
  }

  onMount(() => {
    void load()
    // Requests and answers arrive while the page is open.
    const timer = setInterval(load, 5000)
    return () => clearInterval(timer)
  })

  const waiting = $derived(list?.links.filter((l) => l.status === 'waiting') ?? [])
  const asked = $derived(list?.links.filter((l) => l.status === 'asking' || l.status === 'declined') ?? [])
  const linked = $derived(list?.links.filter((l) => l.status === 'linked') ?? [])

  /** Options first, then the servers; opens on the servers once there are some. */
  let tab = $state<'options' | 'servers' | null>(null)
  const shown = $derived(tab ?? (list?.links.length ? 'servers' : 'options'))

  async function setJoining(open: boolean) {
    try {
      await api.setLinkJoining(open)
      toast(open ? t('lk.join_on') : t('lk.join_off'))
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }

  /** Upload limits offered, kilobits a second. */
  const UPLOAD_CHOICES = [0, 2000, 5000, 10000, 25000, 50000, 100000]

  async function setUpload(kbps: number) {
    try {
      await api.setLinkUpload(kbps)
      toast(t('lk.upload_saved'))
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }

  // Asking another server.
  let address = $state('')
  let askPassword = $state('')
  /** Folders to share; null until the list arrives, then every folder. */
  let askFolders = $state<string[] | null>(null)
  let asking = $state(false)
  $effect(() => {
    if (list && askFolders === null) askFolders = [...list.folders]
  })

  async function ask(e: SubmitEvent) {
    e.preventDefault()
    asking = true
    try {
      const link = await api.askLink(address, askPassword, askFolders ?? [])
      toast(t('lk.asked', { name: link.name }))
      address = ''
      askPassword = ''
      await load()
    } catch (err) {
      toast(err instanceof Error ? err.message : t('lk.ask_failed'), true)
    } finally {
      asking = false
    }
  }

  // Accepting a request.
  let accepting = $state<LinkedServer | null>(null)
  let acceptPassword = $state('')
  let acceptFolders = $state<string[]>([])

  function startAccept(link: LinkedServer) {
    accepting = link
    acceptPassword = ''
    acceptFolders = [...(list?.folders ?? [])]
  }

  async function accept(e: SubmitEvent) {
    e.preventDefault()
    if (!accepting) return
    try {
      await api.acceptLink(accepting.id, acceptPassword, acceptFolders)
      toast(t('lk.linked', { name: accepting.name }))
      accepting = null
      acceptPassword = ''
      await load()
    } catch (err) {
      toast(err instanceof Error ? err.message : t('lk.accept_failed'), true)
    }
  }

  // Changing what's shared with a linked server.
  let editing = $state<number | null>(null)
  let editFolders = $state<string[]>([])

  function startEdit(link: LinkedServer) {
    editing = link.id
    editFolders = [...link.shared]
  }

  async function saveShared(link: LinkedServer) {
    try {
      await api.setLinkShared(link.id, editFolders)
      toast(t('common.saved'))
      editing = null
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }

  let ending = $state<number | null>(null)

  async function remove(link: LinkedServer) {
    try {
      await api.removeLink(link.id)
      const message =
        link.status === 'waiting'
          ? t('lk.declined_named', { name: link.name })
          : link.status === 'linked'
            ? t('lk.ended', { name: link.name })
            : t('lk.removed', { name: link.name })
      toast(message)
      ending = null
      await load()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.remove_failed_short'), true)
    }
  }

  function toggle(folders: string[], folder: string, on: boolean): string[] {
    return on ? [...folders.filter((f) => f !== folder), folder] : folders.filter((f) => f !== folder)
  }
</script>

{#snippet folderPicker(folders: string[], onchange: (next: string[]) => void)}
  {#if list?.folders.length}
    <fieldset class="folders">
      <legend class="small">{t('lk.share_which')}</legend>
      {#each list.folders as folder (folder)}
        <label class="check">
          <input
            type="checkbox"
            checked={folders.includes(folder)}
            onchange={(e) => onchange(toggle(folders, folder, e.currentTarget.checked))}
          />
          <span class="path">{folder}</span>
        </label>
      {/each}
    </fieldset>
  {:else}
    <p class="small muted">{t('lk.no_folders')}</p>
  {/if}
{/snippet}

<Tabs
  wide
  items={[
    ['options', t('lk.options')],
    ['servers', t('lk.servers')],
  ]}
  active={shown}
  onselect={(id) => (tab = id as 'options' | 'servers')}
/>

{#if shown === 'options'}
  <section class="card wide">
    <h2>{t('lk.title')}</h2>
    <p class="small muted">{t('lk.intro')}</p>
    {#if failed}
      <p class="error">{t('lk.load_failed')}</p>
    {:else if list}
      <label class="switch big">
        <input type="checkbox" checked={list.join_open} onchange={(e) => setJoining(e.currentTarget.checked)} />
        <b>{t('lk.allow')}</b>
      </label>
      <p class="small muted">
        {t('lk.allow_note')}
        {#if list.security_code}
          {t('lk.own_code')} <b class="code">{list.security_code}</b>
        {/if}
      </p>
      <label class="stack upload">
        <b>{t('lk.upload')}</b>
        <select value={String(list.upload_kbps)} onchange={(e) => setUpload(Number(e.currentTarget.value))}>
          {#each UPLOAD_CHOICES.includes(list.upload_kbps) ? UPLOAD_CHOICES : [...UPLOAD_CHOICES, list.upload_kbps] as kbps (kbps)}
            <option value={String(kbps)}>{kbps === 0 ? t('lk.upload_none') : t('lk.upload_mbps', { n: (kbps / 1000).toLocaleString(locale.code) })}</option>
          {/each}
        </select>
      </label>
      <p class="small muted">{t('lk.upload_note')}</p>
    {/if}
  </section>
  <LinkCopiesSettings />
{:else}
  <section class="card wide">
    <h3>{t('lk.ask_title')}</h3>
    <p class="small muted">{t('lk.ask_intro')}</p>
    <form class="stack" onsubmit={ask}>
      <label>
        {t('lk.address')}
        <input bind:value={address} placeholder="192.168.1.20" autocomplete="off" required />
      </label>
      {@render folderPicker(askFolders ?? [], (next) => (askFolders = next))}
      <label>
        {t('lk.your_password')}
        <input type="password" bind:value={askPassword} autocomplete="current-password" required />
      </label>
      <div class="buttons">
        <button class="primary" type="submit" disabled={asking}>{asking ? t('lk.asking') : t('lk.ask')}</button>
      </div>
    </form>
  </section>

  {#if waiting.length}
    <section class="card wide">
      <h3>{t('lk.waiting_title')}</h3>
      <p class="small muted">{t('lk.check_code')}</p>
      {#each waiting as link (link.id)}
        <div class="row">
          <div class="grow">
            <b>{link.name}</b>
            <span class="small muted">
              {t('lk.code')} <b class="code">{link.code}</b> · {link.address} · {t('lk.asked_when', {
                when: seen(link.requested_at),
              })}
            </span>
          </div>
          <button class="primary" onclick={() => startAccept(link)}>{t('lk.accept')}</button>
          <button onclick={() => remove(link)}>{t('lk.decline')}</button>
        </div>
        {#if accepting?.id === link.id}
          <form class="stack" onsubmit={accept}>
            {@render folderPicker(acceptFolders, (next) => (acceptFolders = next))}
            <label>
              {t('lk.your_password')}
              <!-- svelte-ignore a11y_autofocus -->
              <input type="password" bind:value={acceptPassword} autocomplete="current-password" autofocus required />
            </label>
            <div class="buttons">
              <button class="primary" type="submit">{t('lk.accept_named', { name: link.name })}</button>
              <button type="button" onclick={() => (accepting = null)}>{t('common.cancel')}</button>
            </div>
          </form>
        {/if}
      {/each}
    </section>
  {/if}

  {#if asked.length}
    <section class="card wide">
      <h3>{t('lk.asked_title')}</h3>
      {#each asked as link (link.id)}
        <div class="row">
          <div class="grow">
            <b>{link.name}</b>
            <span class="small muted">
              {#if link.status === 'declined'}
                {t('lk.said_no')}
              {:else}
                {t('lk.code')} <b class="code">{link.code}</b> · {t('lk.compare')}
              {/if}
            </span>
            {#if link.problem}<span class="small error">{link.problem}</span>{/if}
          </div>
          <button onclick={() => remove(link)}>
            {link.status === 'declined' ? t('common.remove') : t('lk.take_back')}
          </button>
        </div>
      {/each}
    </section>
  {/if}

  {#if list}
    <section class="card wide">
      <h3>{t('lk.linked_title')}</h3>
      {#if linked.length === 0}
        <p class="small muted">{t('lk.none')}</p>
      {/if}
      {#each linked as link (link.id)}
        <div class="linked">
          <div class="head">
            <span class="dot" class:on={link.reachable} title={link.reachable ? t('lk.reachable') : t('lk.unreachable')}
            ></span>
            <b class="name">{link.name}</b>
            <span class="small muted">
              {link.reachable ? t('lk.reachable') : t('lk.last_answered', { when: seen(link.last_contact) })}
            </span>
          </div>
          <p class="facts small muted">
            <span>{link.address}</span>
            {#if link.version}<span>{link.version}</span>{/if}
            <span>{t('lk.security', { code: link.security_code })}</span>
          </p>
          <p class="small">
            {t('lk.they_share', { n: link.their_folders, songs: link.their_songs.toLocaleString() })}
            {t('lk.you_share', { n: link.shared.length })}
          </p>
          {#if link.in_library + link.already_yours > 0}
            <p class="small">
              {t('lk.in_library', { n: link.in_library, count: link.in_library.toLocaleString() })}
              {#if link.already_yours > 0}
                {t('lk.already_yours', { n: link.already_yours, count: link.already_yours.toLocaleString() })}
              {/if}
            </p>
          {/if}
          {#if link.problem}<p class="small error">{link.problem}</p>{/if}
          <LinkCopies {link} onchange={load} />
          {#if editing === link.id}
            {@render folderPicker(editFolders, (next) => (editFolders = next))}
            <div class="buttons">
              <button class="primary" onclick={() => saveShared(link)}>{t('common.save')}</button>
              <button onclick={() => (editing = null)}>{t('common.cancel')}</button>
            </div>
          {:else}
            <div class="buttons">
              <button onclick={() => startEdit(link)}>{t('lk.change_sharing')}</button>
              {#if ending === link.id}
                <button class="danger" onclick={() => remove(link)}>{t('lk.end_named', { name: link.name })}</button>
                <button onclick={() => (ending = null)}>{t('common.cancel')}</button>
              {:else}
                <button class="danger" onclick={() => (ending = link.id)}>{t('lk.end')}</button>
              {/if}
            </div>
            {#if ending === link.id}
              <p class="small muted">{t('lk.end_note', { name: link.name })}</p>
            {/if}
          {/if}
        </div>
      {/each}
    </section>
  {/if}
{/if}

<style>
  .upload {
    margin-top: 14px;
    max-width: 320px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }

  .row:last-of-type {
    border-bottom: none;
  }

  .grow {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .code {
    font-family: ui-monospace, monospace;
    letter-spacing: 0.05em;
    white-space: nowrap;
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 4px 0 12px;
  }

  .stack label {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .folders {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 8px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
  }

  .folders .check {
    flex-direction: row;
    align-items: center;
    gap: 8px;
  }

  .folders .check input {
    flex: none;
    width: auto;
    margin: 0;
  }

  .path {
    overflow-wrap: anywhere;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .linked {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 0;
    border-bottom: 1px solid var(--line);
  }

  .linked:last-of-type {
    border-bottom: none;
  }

  .linked p {
    margin: 0;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
  }

  .name {
    font-size: 1.05rem;
  }

  .dot {
    width: 10px;
    height: 10px;
    flex: none;
    border-radius: 50%;
    background: var(--line);
  }

  .dot.on {
    background: var(--good, #3a9a5b);
  }

  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
  }
</style>
