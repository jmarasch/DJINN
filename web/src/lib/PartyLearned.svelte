<script lang="ts">
  // What parties under one party mode (or none: Everyday) taught DJINN.
  import { api } from './api'
  import { toast } from './state.svelte'
  import { locale, t } from './i18n.svelte'
  import type { Learned } from './types'

  let { id }: { id: number } = $props()
  let learned = $state<Learned | null>(null)

  $effect(() => {
    api
      .partyLearned(id)
      .then((found) => (learned = found))
      .catch((e) => toast(e instanceof Error ? e.message : t('common.load_failed'), true))
  })

  /** "2.1x" for a weight, as how much more or less often it comes up. */
  const factor = (w: number) =>
    `${w.toLocaleString(locale.code, { maximumFractionDigits: w >= 10 ? 0 : 1, minimumFractionDigits: w >= 10 ? 0 : 1 })}x`
  const nothingLearned = $derived(
    learned !== null &&
      [learned.songs, learned.artists, learned.genres].every((e) => !e.favored.length && !e.avoided.length),
  )
</script>

{#if learned}
  <div class="learned">
    {#if nothingLearned}
      <p class="small muted">{t('sp.nothing')}</p>
    {:else}
      {#snippet list<T>(title: string, items: T[], name: (item: T) => string, weight: (item: T) => number)}
        {#if items.length}
          <h4>{title}</h4>
          <ol>
            {#each items as item, i (i)}
              <li>
                <span class="ellipsis">{name(item)}</span>
                <span class="muted small factor">{factor(weight(item))}</span>
              </li>
            {/each}
          </ol>
        {/if}
      {/snippet}
      {#each [[t('sp.favored'), 'favored'], [t('sp.avoided'), 'avoided']] as const as [heading, side] (side)}
        {#if learned.songs[side].length || learned.artists[side].length || learned.genres[side].length}
          <h3>{heading}</h3>
          {@render list(
            t('sp.songs'),
            learned.songs[side],
            (s) => `${s.track.title}${s.track.artist ? ` · ${s.track.artist}` : ''}`,
            (s) => s.weight,
          )}
          {@render list(t('sp.artists'), learned.artists[side], (a) => a.artist.name, (a) => a.weight)}
          {@render list(t('sp.genres'), learned.genres[side], (g) => g.name, (g) => g.weight)}
        {/if}
      {/each}
      <p class="small muted">
        {t('sp.number_note')}
      </p>
    {/if}
  </div>
{/if}

<style>
  .learned {
    padding: 4px 0 12px;
    border-bottom: 1px solid var(--line);
  }

  .learned h3 {
    margin: 12px 0 4px;
    font-size: 0.9375rem;
  }

  .learned h4 {
    margin: 8px 0 2px;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .learned ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .learned li {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    padding: 3px 0;
  }

  .factor {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
</style>
