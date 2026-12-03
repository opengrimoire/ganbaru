<script lang="ts">
  /** Stands in for the settings popover, reporting its unsaved state from an effect the way the settings panel does. */
  let { onDirtyChange }: { onDirtyChange: (dirty: boolean) => void } = $props();
  let dirty = $state(false);

  $effect(() => {
    onDirtyChange(dirty);
  });
</script>

<div data-settings-popover>
  <button type="button" data-make-dirty onclick={() => (dirty = true)}>edit</button>
</div>
