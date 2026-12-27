<script lang="ts">
  import type { MusicTabReadProgress } from "$lib/api/music";

  /** Phones have no browser that reads a playlist, so there is nothing to follow. */
  let { progress, class: className }: { progress: MusicTabReadProgress | null; class?: string } = $props();
</script>
