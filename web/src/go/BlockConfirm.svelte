<script lang="ts">
  // "Are you sure?" before DJINN GO never plays an artist, album or genre for you.
  import { t } from '../lib/i18n.svelte'
  import Sheet from '../lib/Sheet.svelte'
  import Icon from '../lib/Icon.svelte'
  import { setBlock } from './player.svelte'
  import { ui } from './ui.svelte'

  const close = () => (ui.blocking = null)

  function confirm() {
    const block = ui.blocking
    close()
    if (block) setBlock(block.kind, block.ref, true)
  }
</script>

{#if ui.blocking}
  {@const block = ui.blocking}
  <Sheet title={t(`gb.title_${block.kind}`, { name: block.name })} onclose={close}>
    <p>{t(`gb.explain_${block.kind}`, { name: block.name })}</p>
    <p class="small muted">{t('gb.still_yours')}</p>
    <div class="buttons">
      <button class="primary" onclick={confirm}><Icon name="heart-off" /> {t('gb.confirm')}</button>
      <button onclick={close}>{t('common.cancel')}</button>
    </div>
  </Sheet>
{/if}

<style>
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
</style>
