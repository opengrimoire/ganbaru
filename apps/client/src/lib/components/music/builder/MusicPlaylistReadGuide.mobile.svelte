<script lang="ts">
  import type { MusicTabReadProgress } from "$lib/api/music";

  /** Phones have no browser that reads a playlist, so there is nothing to explain or to follow. */
  let { opensPage, reading, progress, class: className }: {
    opensPage: boolean;
    reading: boolean;
    progress: MusicTabReadProgress | null;
    class?: string;
  } = $props();
</script>
