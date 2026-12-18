<script lang="ts">
  // "Are you sure?" as a window of DJINN's own, with a box to stop asking.
  import { t } from './i18n.svelte'
  import FloatingWindow from './FloatingWindow.svelte'

  let {
    title,
    text,
    yes,
    onanswer,
  }: {
    title: string
    text: string
    /** The button that goes ahead. */
    yes: string
    onanswer: (go: boolean, dontAsk: boolean) => void
  } = $props()

  let dontAsk = $state(false)
  const focus = (node: HTMLElement) => node.focus()
</script>

<FloatingWindow {title} onclose={() => onanswer(false, false)}>
  <p>{text}</p>
  <label><input type="checkbox" bind:checked={dontAsk} /> {t('gb.dont_ask')}</label>
  {#snippet footer()}
    <button onclick={() => onanswer(false, false)}>{t('common.cancel')}</button>
    <button class="primary" use:focus onclick={() => onanswer(true, dontAsk)}>{yes}</button>
  {/snippet}
</FloatingWindow>

<style>
  p {
    margin: 0;
  }

  label {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: 10px;
  }

  input {
    flex: none;
    width: 20px;
    height: 20px;
    min-height: 20px;
    margin: 0;
  }
</style>
