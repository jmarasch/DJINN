<script lang="ts">
  // Admin > Library > Library Settings: which fields DJINN fills in from the
  // files' tags. A clear (like Clear and Rebuild Genres) switches its field
  // off, so new songs still come in while that field is being worked on in
  // DJINN; switching it back on fills the gaps from the tags.
  import { onMount } from 'svelte'
  import { api } from './api'
  import { toast } from './state.svelte'
  import { t } from './i18n.svelte'

  let fill = $state<{ genre: boolean } | null>(null)
  let busy = $state(false)

  onMount(async () => {
    fill = await api.fillFromTags().catch(() => null)
  })

  async function set(genre: boolean) {
    busy = true
    try {
      await api.setFillFromTags({ genre })
      fill = { genre }
      toast(genre ? t('fill.on') : t('fill.off'))
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.failed'), true)
      fill = await api.fillFromTags().catch(() => null)
    } finally {
      busy = false
    }
  }
</script>

{#if fill}
  <section class="card wide" data-advanced>
    <h2>{t('fill.title')}</h2>
    <p class="small muted">{t('fill.note')}</p>
    <label class="switch big">
      <input type="checkbox" checked={fill.genre} disabled={busy} onchange={(e) => set(e.currentTarget.checked)} />
      {t('fill.genre')}
    </label>
    <p class="small muted">{t('fill.genre_note')}</p>
  </section>
{/if}
