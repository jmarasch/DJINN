<script lang="ts">
  // The heart for a genre in the party app. Hidden from guests.
  import { favorites, loadFavorites, toggleGenreFavorite } from './favorites.svelte'
  import { genreKey } from './format'
  import { t } from './i18n.svelte'
  import Icon from './Icon.svelte'
  import { hasPlaylists } from './state.svelte'

  let { name }: { name: string } = $props()

  $effect(() => {
    void loadFavorites()
  })

  const liked = $derived(favorites.genre.has(genreKey(name)))
</script>

{#if hasPlaylists()}
  <button class="heart" class:liked aria-label={t('gb.like_genre')} aria-pressed={liked} onclick={() => toggleGenreFavorite(name)}>
    <Icon name={liked ? 'heart' : 'heart-outline'} />
  </button>
{/if}

<style>
  .heart {
    flex: none;
    width: 44px;
    min-height: 40px;
    padding: 0;
    color: var(--muted);
  }

  .heart.liked {
    color: var(--accent);
  }
</style>
