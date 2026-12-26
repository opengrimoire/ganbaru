<script lang="ts" module>
  import type { MusicTabService } from "$lib/api/music";

  /** Phones have no browser access to read. */
  export async function readMusicTabAccess(): Promise<void> {}

  /** Phones have no browser extension to set up, so no screen starts with the guide. */
  export function startsWithMusicTabAccess(_service: MusicTabService): boolean {
    return false;
  }
</script>

<script lang="ts">
  let { service, onGranted }: { service: MusicTabService; onGranted: () => void } = $props();
</script>
