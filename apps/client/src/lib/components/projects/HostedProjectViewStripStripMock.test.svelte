<script lang="ts">
  /** Stands in for the project view strip with only the settings button. */
  let { onToggleSettings }: { onToggleSettings: () => void } = $props();
</script>

<button type="button" data-strip-settings onclick={onToggleSettings}>settings</button>
