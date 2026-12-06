<script lang="ts">
  import { t } from './i18n.svelte'
  import type { SearchMode } from './lyricSearch.svelte'

  // Search everything (names, descriptions, a few lyric matches) or only
  // songs' words, for a line remembered from a song.
  let { mode = $bindable() }: { mode: SearchMode } = $props()
</script>

<div class="mode" role="group" aria-label={t('search.mode')}>
  <button class:active={mode === 'all'} aria-pressed={mode === 'all'} onclick={() => (mode = 'all')}>
    {t('search.mode_all')}
  </button>
  <button class:active={mode === 'lyrics'} aria-pressed={mode === 'lyrics'} onclick={() => (mode = 'lyrics')}>
    {t('search.mode_lyrics')}
  </button>
</div>

<style>
  .mode {
    display: inline-flex;
    gap: 4px;
    margin-top: 8px;
    padding: 3px;
    border-radius: 10px;
    background: var(--surface-2);
  }

  button {
    min-height: 30px;
    padding: 0 14px;
    border-radius: 8px;
    background: none;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  button.active {
    background: var(--surface-3);
    color: var(--text);
    font-weight: 600;
  }
</style>
