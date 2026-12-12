<script lang="ts">
  // The crossed-out heart on the player: the song pauses and this asks
  // whether to never play the song, its album or its artist again. A choice
  // stops it, takes what matches out of the queue and plays the next song;
  // closing it carries on playing. What's already never played can be
  // played again from here.
  import { t } from '../lib/i18n.svelte'
  import Icon from '../lib/Icon.svelte'
  import Sheet from '../lib/Sheet.svelte'
  import type { Track } from '../lib/types'
  import { isBlocked, neverPlayCurrent, setBlock, toggle } from './player.svelte'

  let { song, resume, onclose }: { song: Track; resume: boolean; onclose: () => void } = $props()

  type Kind = 'track' | 'album' | 'artist'

  const choices = $derived(
    [
      { kind: 'track' as Kind, ref: song.id, name: song.title },
      song.album_id !== null && song.album ? { kind: 'album' as Kind, ref: song.album_id, name: song.album } : null,
      song.artist_id !== null && song.artist ? { kind: 'artist' as Kind, ref: song.artist_id, name: song.artist } : null,
    ].filter((c) => c !== null),
  )

  function cancel() {
    onclose()
    if (resume) toggle()
  }

  function never(kind: Kind) {
    onclose()
    neverPlayCurrent(kind)
  }

  function again(kind: Kind, ref: number) {
    setBlock(kind, ref, false)
    cancel()
  }
</script>

<Sheet title={t('gb.now_title')} onclose={cancel}>
  <p class="small muted">{t('gb.now_note')}</p>
  <div class="choices">
    {#each choices as choice (choice.kind)}
      {#if isBlocked(choice.kind, choice.ref)}
        <button onclick={() => again(choice.kind, choice.ref)}>
          {t('gb.unblock_named', { name: choice.name })}
        </button>
      {:else}
        <button class="never" onclick={() => never(choice.kind)}>
          <Icon name="heart-off" />
          <span>{t(`gb.now_${choice.kind === 'track' ? 'song' : choice.kind}`, { name: choice.name })}</span>
        </button>
      {/if}
    {/each}
    <button onclick={cancel}>{t('common.cancel')}</button>
  </div>
</Sheet>

<style>
  .choices {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 12px;
  }

  .choices > button {
    justify-content: flex-start;
    width: 100%;
    text-align: left;
  }

  .never span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
