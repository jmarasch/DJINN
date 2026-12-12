<script lang="ts">
  // Admin > Visualizers: what node screens draw, for the whole house. Kept
  // on this server and sent to each node; a node can have its own instead
  // (Admin > Nodes > Screen, or the node's own page). Two tabs: DJINN's
  // styles and the rotation, and the MilkDrop library of added presets.
  import { t } from './i18n.svelte'
  import { onMount } from 'svelte'
  import { houseVisuals, loadHouseVisuals, saveHouseVisuals } from './houseVisuals.svelte'
  import VisualsEditor from './VisualsEditor.svelte'

  let { part }: { part: 'styles' | 'milk' } = $props()

  onMount(() => void loadHouseVisuals())
</script>

<section class="card">
  <h2>{part === 'milk' ? t('admin.sub.milkdrop') : t('vp.title')}</h2>
  <p class="small muted">
    {part === 'milk' ? t('vp.milk_intro') : t('vp.intro')}
  </p>
  {#if houseVisuals.failed}
    <p class="error">{t('vp.failed')}</p>
  {:else if houseVisuals.value}
    <VisualsEditor value={houseVisuals.value} onchange={saveHouseVisuals} {part} />
  {/if}
</section>
