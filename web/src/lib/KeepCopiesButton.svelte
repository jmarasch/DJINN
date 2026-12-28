<script lang="ts">
  import { t } from './i18n.svelte'
  import { api } from './api'
  import { toast } from './state.svelte'

  /** For admins, on an album or artist with songs from a linked server:
   *  chooses it for the "chosen artists and albums" kind of keeping copies. */
  let { kind, id }: { kind: 'artist' | 'album'; id: number } = $props()

  let choice = $state<{ linked: boolean; chosen: boolean } | null>(null)

  $effect(() => {
    choice = null
    api
      .keepChoice(kind, id)
      .then((c) => (choice = c))
      .catch(() => (choice = null))
  })

  async function toggle() {
    if (!choice) return
    const chosen = !choice.chosen
    try {
      await api.setKeepChoice(kind, id, chosen)
      choice = { ...choice, chosen }
      toast(chosen ? t('lk.keep_chosen_on') : t('lk.keep_chosen_off'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }
</script>

{#if choice && (choice.linked || choice.chosen)}
  <button class="pill" class:on={choice.chosen} aria-pressed={choice.chosen} onclick={toggle} title={t('lk.keep_button_note')}>
    {choice.chosen ? t('lk.keep_button_on') : t('lk.keep_button')}
  </button>
{/if}

<style>
  .on {
    border-color: var(--accent-2);
    box-shadow: var(--glow);
  }
</style>
