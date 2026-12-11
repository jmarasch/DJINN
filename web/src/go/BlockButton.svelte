<script lang="ts">
  // Never play this artist, album or genre for me. Lit while it's never
  // played; a tap then plays it again, with no question.
  import { t } from '../lib/i18n.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { BlockKind } from '../lib/types'
  import { isBlocked, setBlock } from './player.svelte'
  import { ui } from './ui.svelte'

  let { kind, ref, name, size = 22 }: { kind: BlockKind; ref: string | number; name: string; size?: number } = $props()

  const blocked = $derived(isBlocked(kind, ref))
</script>

<button
  class="icon block"
  class:blocked
  aria-pressed={blocked}
  aria-label={blocked ? t('gb.unblock_named', { name }) : t(`gb.block_${kind}`)}
  title={blocked ? t('gb.unblock_named', { name }) : t(`gb.block_${kind}`)}
  onclick={(e) => {
    e.preventDefault()
    e.stopPropagation()
    if (blocked) setBlock(kind, ref, false)
    else ui.blocking = { kind, ref, name }
  }}
>
  <Icon name="heart-off" {size} />
</button>

<style>
  .block {
    color: var(--muted);
  }

  .block:not(.blocked) :global(.ban) {
    fill: currentColor;
  }

  .block.blocked {
    color: var(--text);
    border-color: var(--bad);
  }
</style>
