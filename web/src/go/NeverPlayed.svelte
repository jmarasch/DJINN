<script lang="ts">
  // Your account's list of songs, artists, albums and genres DJINN GO never
  // plays for you, each with a way to play it again, and whether to ask first.
  import { api } from '../lib/api'
  import { t } from '../lib/i18n.svelte'
  import Icon from '../lib/Icon.svelte'
  import type { GoBlock } from '../lib/types'
  import { blockAsk, blockId, blocks, setBlock, setBlockAsk } from './player.svelte'

  let list = $state<GoBlock[] | null>(null)

  $effect(() => {
    api
      .goBlocks()
      .then((found) => (list = found))
      .catch(() => (list = []))
  })

  // What was unblocked here or elsewhere drops out of the list as it goes.
  const shown = $derived((list ?? []).filter((b) => blocks.has(blockId(b.kind, b.ref))))

  const href = (b: GoBlock) =>
    b.kind === 'genre' ? `#/genre/${encodeURIComponent(b.name)}` : `#/${b.kind}/${b.ref}`
</script>

<section class="card">
  <h2>{t('gb.list_title')}</h2>
  <p class="small muted">{t('gb.list_note')}</p>
  {#if list && !shown.length}
    <p class="muted">{t('gb.list_empty')}</p>
  {/if}
  {#each shown as block (block.kind + block.ref)}
    <div class="never-row">
      <Icon name="heart-off" size={18} />
      {#if block.kind === 'track'}<span class="name">{block.name}</span>{:else}<a href={href(block)}>{block.name}</a>{/if}
      <span class="muted small">{t(`gb.kind_${block.kind}`)}</span>
      <button onclick={() => setBlock(block.kind, block.ref, false)}>{t('gb.unblock')}</button>
    </div>
  {/each}
  <label class="switch ask">
    <input type="checkbox" checked={blockAsk.on} onchange={(e) => setBlockAsk(e.currentTarget.checked)} />
    {t('gb.ask_setting')}
  </label>
</section>

<style>
  .never-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 0;
  }

  .never-row button {
    flex: none;
    white-space: nowrap;
    min-height: 36px;
    padding: 0 12px;
    border: 1px solid var(--edge);
  }

  .ask {
    margin-top: 10px;
  }

  .never-row a, .never-row .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
