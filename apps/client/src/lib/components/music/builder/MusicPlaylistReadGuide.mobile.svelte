<script lang="ts">
  import type { MusicTabReadProgress } from "$lib/api/music";

  /** Phones have no browser that reads a playlist, so there is nothing to explain or to follow. */
  let { opensPage, reading, progress }: {
    opensPage: boolean;
    reading: boolean;
    progress: MusicTabReadProgress | null;
  } = $props();
</script>
