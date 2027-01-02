<script lang="ts">
  // Adding a genre to a party mode: tick which of its sub-genres go along.
  // Opened again for one that's there, it shows what's ticked now.
  import { api } from './api'
  import Sheet from './Sheet.svelte'
  import { toast } from './state.svelte'
  import { t } from './i18n.svelte'
  import type { GenreKinds, ModeRule, NamedModeRule } from './types'

  let {
    name,
    lean,
    rules,
    onclose,
    onsave,
  }: {
    name: string
    lean: boolean
    rules: NamedModeRule[]
    onclose: () => void
    onsave: (add: ModeRule[], remove: ModeRule[]) => void
  } = $props()

  let found = $state<GenreKinds | null>(null)
  let ticked = $state<Record<string, boolean>>({})

  const has = (genre: string) =>
    rules.some((r) => r.kind === 'genre' && r.lean === lean && r.ref.toLowerCase() === genre.toLowerCase())

  $effect(() => {
    api
      .genreKinds(name)
      .then((kinds) => {
        // A genre new to the mode starts with all its kinds, none of the
        // ones that are only close to it.
        const fresh = !has(kinds.name)
        ticked = {
          [kinds.name]: true,
          ...Object.fromEntries(kinds.kinds.map((k) => [k.name, fresh || has(k.name)])),
          ...Object.fromEntries(kinds.near.map((k) => [k.name, has(k.name)])),
        }
        found = kinds
      })
      .catch((e) => {
        toast(e.message, true)
        onclose()
      })
  })

  function all(on: boolean) {
    for (const kind of found?.kinds ?? []) ticked[kind.name] = on
  }

  function save() {
    const names = Object.keys(ticked)
    const rule = (ref: string): ModeRule => ({ kind: 'genre', ref, lean })
    onsave(
      names.filter((n) => ticked[n]).map(rule),
      names.filter((n) => !ticked[n] && has(n)).map(rule),
    )
  }
</script>

{#if found}
  <Sheet title={t(lean ? 'pm.lean_genre' : 'pm.ban_genre', { name: found.name })} {onclose}>
    <label class="switch">
      <input type="checkbox" bind:checked={ticked[found.name]} />
      <span>{found.name} <span class="small muted">{t('count.songs', { n: found.songs })}</span></span>
    </label>
    {#if found.kinds.length}
      <div class="head">
        <h3>{t('pm.kinds')}</h3>
        <button class="small-button" onclick={() => all(true)}>{t('pm.all')}</button>
        <button class="small-button" onclick={() => all(false)}>{t('pm.no_kinds')}</button>
      </div>
      {#each found.kinds as kind (kind.name)}
        <label class="switch" style:margin-left="{Math.min(kind.depth - 1, 4) * 18}px">
          <input type="checkbox" bind:checked={ticked[kind.name]} />
          <span>{kind.name} <span class="small muted">{t('count.songs', { n: kind.songs })}</span></span>
        </label>
      {/each}
    {/if}
    {#if found.near.length}
      <h3>{t('pm.near')}</h3>
      {#each found.near as kind (kind.name)}
        <label class="switch">
          <input type="checkbox" bind:checked={ticked[kind.name]} />
          <span>{kind.name} <span class="small muted">{t('count.songs', { n: kind.songs })}</span></span>
        </label>
      {/each}
    {/if}
    <div class="save"><button class="primary" onclick={save}>{t('common.save')}</button></div>
  </Sheet>
{/if}

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  h3 {
    flex: 1;
    margin: 12px 0 4px;
    font-size: 0.9375rem;
  }

  .save {
    position: sticky;
    bottom: 0;
    padding: 12px 0;
    background: var(--surface);
  }

  .save button {
    width: 100%;
  }
</style>
