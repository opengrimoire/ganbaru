<script lang="ts">
  import type { MusicTabReadProgress, MusicTabService } from "$lib/api/music";

  /** Phones play no online music and take no links, so there is nothing to explain. */
  let { topic, service, reading, progress, error }: {
    topic: "playback" | "playlist-read";
    service: MusicTabService;
    reading: boolean;
    progress: MusicTabReadProgress | null;
    error: string | null;
  } = $props();
</script>
