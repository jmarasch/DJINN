<script lang="ts">
  // A playlist that keeps itself: Recently added or Never played. Nobody
  // edits it; it can play as the auto mix like any other.
  import { api } from '../lib/api'
  import Icon from '../lib/Icon.svelte'
  import TrackRow from '../lib/TrackRow.svelte'
  import { app, canStartAutoMix, toast } from '../lib/state.svelte'
  import { t } from '../lib/i18n.svelte'
  import type { BuiltIn, BuiltInSongs } from '../lib/types'

  let { list }: { list: BuiltIn } = $props()
  let found = $state<BuiltInSongs | null>(null)

  const playing = $derived(app.player.playlist?.id === (list === 'recently_added' ? -3 : -4))

  $effect(() => {
    // A party mode hides what it bans.
    void app.partyMode
    api
      .builtInSongs(list)
      .then((songs) => (found = songs))
      .catch((e) => toast(e.message, true))
  })

  async function attempt(action: () => Promise<unknown>, done: string) {
    try {
      await action()
      toast(done)
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
    }
  }
</script>

<h1>{t(`pls.${list}`)}</h1>
<p class="muted small">
  {t(`pls.${list}_note`)}
  {#if playing}· <b class="accent">{t('pl.playing_now')}</b>{/if}
</p>

{#if canStartAutoMix() && found?.total}
  <div class="actions">
    {#if playing}
      <button onclick={() => attempt(() => api.stopPlaylist(), t('pl.stopped'))}>{t('pl.stop')}</button>
    {:else}
      <button class="primary" onclick={() => attempt(() => api.playBuiltIn(list), t('pl.playing', { name: t(`pls.${list}`) }))}>
        <Icon name="play" size={20} /> {t('pl.play')}
      </button>
    {/if}
  </div>
{/if}

{#if found}
  {#if found.total > found.tracks.length}
    <p class="muted small">{t('pls.some_of', { n: found.tracks.length, total: found.total })}</p>
  {/if}
  {#each found.tracks as track (track.id)}
    <TrackRow {track} />
  {:else}
    <p class="muted">{t(`pls.${list}_none`)}</p>
  {/each}
{/if}

<style>
  h1 {
    margin: 4px 0 2px;
  }

  .accent {
    color: var(--accent);
  }

  .actions {
    margin: 12px 0;
  }
</style>
