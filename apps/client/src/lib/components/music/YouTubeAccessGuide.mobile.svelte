<script lang="ts" module>
  /** Phones have no browser extension to set up, so no screen starts with the guide. */
  export function startsWithYouTubeAccess(): boolean {
    return false;
  }
</script>

<script lang="ts">
  let { onGranted }: { onGranted: () => void } = $props();
</script>
