<script lang="ts">
  // Admin > Smart Play > Party Modes: make modes ahead of time, start one,
  // and see what parties under each have taught DJINN.
  import { api } from './api'
  import Icon from './Icon.svelte'
  import PartyLearned from './PartyLearned.svelte'
  import PartyModeEditor from './PartyModeEditor.svelte'
  import { app, toast } from './state.svelte'
  import { t } from './i18n.svelte'
  import { EVERYDAY, type PartyStyle } from './types'

  let modes = $state<PartyStyle[]>([])
  let newName = $state('')
  let editing = $state<number | null>(null)
  /** The mode whose learning is shown. */
  let showing = $state<number | null>(null)
  /** Goes up when what's learned is cleared, so an open list reads again. */
  let cleared = $state(0)

  const active = $derived(app.partyMode?.id ?? null)
  const everyday = $derived(modes.find((m) => m.id === EVERYDAY))
  const own = $derived(modes.filter((m) => m.id !== EVERYDAY))

  $effect(() => {
    void active
    load().catch((e) => toast(e.message, true))
  })

  async function load() {
    modes = (await api.smartPlay()).styles
  }

  async function attempt(action: () => Promise<unknown>, done?: string) {
    try {
      await action()
      if (done) toast(done)
      await load()
      return true
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
      return false
    }
  }

  async function add(e: SubmitEvent) {
    e.preventDefault()
    const name = newName.trim()
    await attempt(async () => {
      editing = (await api.createPartyStyle(name)).id
      newName = ''
    })
  }

  function rename(mode: PartyStyle) {
    const name = prompt(t('pm.rename_q'), mode.name)?.trim()
    if (name && name !== mode.name) attempt(() => api.renamePartyStyle(mode.id, name))
  }

  async function clear(mode: PartyStyle) {
    if (!confirm(t('sp.clear_q', { name: mode.name }))) return
    if (await attempt(() => api.clearPartyStyle(mode.id), t('sp.fresh', { name: mode.name }))) cleared++
  }

  function remove(mode: PartyStyle) {
    if (!confirm(t('pm.delete_q', { name: mode.name }))) return
    attempt(() => api.deletePartyStyle(mode.id), t('sp.deleted', { name: mode.name }))
  }
</script>

{#snippet learning(mode: PartyStyle)}
  <button
    class="small-button"
    aria-expanded={showing === mode.id}
    onclick={() => (showing = showing === mode.id ? null : mode.id)}
  >
    {showing === mode.id ? t('sp.hide_learned') : t('sp.learned')}
  </button>
  <button class="small-button" disabled={!mode.requests && !mode.plays} onclick={() => clear(mode)}>{t('sp.clear')}</button>
{/snippet}

{#snippet learned(mode: PartyStyle)}
  {#if showing === mode.id}
    {#key `${mode.id}:${cleared}`}<PartyLearned id={mode.id} />{/key}
  {/if}
{/snippet}

{#if editing !== null}
  {#key editing}
    <PartyModeEditor
      id={editing}
      onclose={() => {
        editing = null
        load().catch((e) => toast(e.message, true))
      }}
    />
  {/key}
{:else}
  <section class="card">
    <h2>{t('pm.title')}</h2>
    <p class="small muted">{t('pm.intro')}</p>
    {#each own as mode (mode.id)}
      <div class="mode">
        <div class="grow">
          <div>
            {mode.name}
            {#if mode.id === active}<span class="badge">{t('pm.on')}</span>{/if}
          </div>
          <div class="small muted">
            {t('pm.leans', { n: mode.leans })} · {t('pm.bans', { n: mode.bans })} · {t('sp.requests', { n: mode.requests })} ·
            {t('count.plays', { n: mode.plays })}
          </div>
          <div class="buttons">
            {#if mode.id === active}
              <button class="small-button primary" onclick={() => attempt(api.stopPartyMode, t('pm.stopped', { name: mode.name }))}>
                {t('pm.stop')}
              </button>
            {:else}
              <button
                class="small-button primary"
                onclick={() => attempt(() => api.startPartyMode(mode.id), t('pm.started', { name: mode.name }))}
              >
                {t('pm.start')}
              </button>
            {/if}
            <button class="small-button" onclick={() => (editing = mode.id)}>{t('pm.edit')}</button>
            <button class="small-button" onclick={() => rename(mode)}>{t('common.rename')}</button>
            {@render learning(mode)}
          </div>
        </div>
        {#if mode.id !== active}
          <button class="icon-only" aria-label={t('sp.delete', { name: mode.name })} onclick={() => remove(mode)}>
            <Icon name="close" />
          </button>
        {/if}
      </div>
      {@render learned(mode)}
    {:else}
      <p class="small muted">{t('pm.none')}</p>
    {/each}
    <form class="new" onsubmit={add}>
      <input placeholder={t('pm.new')} bind:value={newName} maxlength="40" required />
      <button class="primary">{t('pm.make')}</button>
    </form>
  </section>

  {#if everyday}
    <section class="card">
      <h2>{everyday.name}</h2>
      <p class="small muted">
        {t('pm.everyday_note')}
        {t('sp.requests', { n: everyday.requests })} · {t('count.plays', { n: everyday.plays })}
      </p>
      <div class="buttons">{@render learning(everyday)}</div>
      {@render learned(everyday)}
    </section>
  {/if}
{/if}

<style>
  .mode {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  .badge {
    margin-left: 6px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--accent-text);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
  }

  .new {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }

  .new input {
    flex: 1;
    min-width: 0;
  }
</style>
