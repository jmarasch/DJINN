<script lang="ts">
  import { t } from './i18n.svelte'
  import { lyricPieces } from './lyricSearch.svelte'

  // The lyric line a search matched, under its song, with the words typed lit.
  let { line, query, how }: { line: string; query: string; how?: string } = $props()

  const pieces = $derived(lyricPieces(line, query))
</script>

<p class="quote">
  “{#each pieces as piece, i (i)}{#if piece.hit}<mark>{piece.text}</mark>{:else}{piece.text}{/if}{/each}”
  {#if how === 'close'}<span class="close">{t('search.close_match')}</span>{/if}
</p>

<style>
  .quote {
    margin: -4px 0 10px 56px;
    color: var(--muted);
    font-size: 0.875rem;
    font-style: italic;
  }

  mark {
    padding: 0 1px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--accent) 28%, transparent);
    color: var(--text);
    font-style: normal;
  }

  .close {
    margin-left: 6px;
    padding: 1px 6px;
    border: 1px solid var(--line);
    border-radius: 999px;
    font-size: 0.6875rem;
    font-style: normal;
    vertical-align: 1px;
  }
</style>
