<script lang="ts">
  // The genre list's names as suggestions for any genre box that points at
  // GENRE_LIST_ID.
  import { onMount } from 'svelte'
  import { GENRE_LIST_ID, genreNames, loadGenreNames } from './genreNames.svelte'

  onMount(() => void loadGenreNames())
</script>

<datalist id={GENRE_LIST_ID}>
  {#each genreNames.list as name (name)}<option value={name}></option>{/each}
</datalist>
