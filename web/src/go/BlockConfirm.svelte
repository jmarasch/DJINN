<script lang="ts">
  // "Are you sure?" before DJINN GO never plays a song, artist, album or
  // genre for you, unless "Don't ask me again" was ticked on this device.
  import { t } from '../lib/i18n.svelte'
  import Sheet from '../lib/Sheet.svelte'
  import Icon from '../lib/Icon.svelte'
  import { setBlock, setBlockAsk } from './player.svelte'
  import { ui } from './ui.svelte'

  let dontAsk = $state(false)

  const close = () => {
    ui.blocking = null
    dontAsk = false
  }

  function confirm() {
    const block = ui.blocking
    if (dontAsk) setBlockAsk(false)
    close()
    if (block) setBlock(block.kind, block.ref, true)
  }
</script>

{#if ui.blocking}
  {@const block = ui.blocking}
  <Sheet title={t(`gb.title_${block.kind}`, { name: block.name })} onclose={close}>
    <p>{t(`gb.explain_${block.kind}`, { name: block.name })}</p>
    <p class="small muted">{t('gb.still_yours')}</p>
    <label class="check"><input type="checkbox" bind:checked={dontAsk} /> {t('gb.dont_ask')}</label>
    <div class="buttons">
      <button class="primary" onclick={confirm}><Icon name="heart-off" /> {t('gb.confirm')}</button>
      <button onclick={close}>{t('common.cancel')}</button>
    </div>
  </Sheet>
{/if}

<style>
  .check {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    margin-top: 8px;
  }

  .check input {
    flex: none;
    width: 20px;
    height: 20px;
    min-height: 20px;
    margin: 0;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
</style>
