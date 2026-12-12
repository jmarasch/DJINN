<script lang="ts">
  // The heart for a song, album or artist. One you chose never to play
  // shows the crossed-out heart instead, and a tap plays it again.
  import { t } from '../lib/i18n.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { LikeKind } from '../lib/types'
  import { isBlocked, likes, setBlock, toggleLike } from './player.svelte'

  let { kind, id, name, size = 20 }: { kind: LikeKind; id: number; name: string; size?: number } = $props()

  const liked = $derived(likes[kind].has(id))
  const blocked = $derived(isBlocked(kind, id))
</script>

{#if blocked}
<button
  class="like never"
  aria-label={t('gb.unblock_named', { name })}
  title={t('gb.unblock_named', { name })}
  onclick={(e) => {
    e.preventDefault()
    e.stopPropagation()
    setBlock(kind, id, false)
  }}
>
  <Icon name="heart-off" {size} />
</button>
{:else}
<button
  class="like"
  class:liked
  aria-label={liked ? `Unlike ${name}` : `Like ${name}`}
  aria-pressed={liked}
  onclick={(e) => {
    e.preventDefault()
    e.stopPropagation()
    toggleLike(kind, id)
  }}
>
  <Icon name={liked ? 'heart' : 'heart-outline'} {size} />
</button>
{/if}

<style>
  .like {
    flex: none;
    width: 40px;
    min-height: 40px;
    padding: 0;
    background: transparent;
    color: var(--muted);
  }

  .like.never {
    color: var(--text);
  }

  .like.liked {
    color: var(--accent);
  }
</style>
