<script lang="ts">
  // A song's lyrics on demand, from anywhere (the song menu). Static, since
  // the song isn't the one playing: timed lines show without following along.
  import { t } from './i18n.svelte'
  import { api } from './api'
  import type { Lyrics } from './types'
  import LyricsView from './LyricsView.svelte'
  import Sheet from './Sheet.svelte'

  let {
    song,
    onclose,
    above = false,
  }: {
    song: { id: number; title: string }
    onclose: () => void
    above?: boolean
  } = $props()

  let lyrics = $state<Lyrics | null | undefined>(undefined)

  $effect(() => {
    let live = true
    api
      .trackLyrics(song.id)
      .then((l) => live && (lyrics = l))
      .catch(() => live && (lyrics = null))
    return () => {
      live = false
    }
  })
</script>

<Sheet title={song.title} {onclose} {above}>
  <LyricsView {lyrics} position={() => 0} {song} />
</Sheet>
