<script lang="ts">
  import CollectionSelectionCheckbox from "$lib/components/collections/CollectionSelectionCheckbox.svelte";

  /** The selection control of a List section or group header, always shown like the task rows' controls. */
  let {
    allSelected,
    partiallySelected,
    disabled,
    ariaLabel,
    onToggle,
  }: {
    allSelected: boolean;
    partiallySelected: boolean;
    disabled: boolean;
    ariaLabel: string;
    onToggle: () => void;
  } = $props();
</script>

<CollectionSelectionCheckbox checked={allSelected} indeterminate={partiallySelected} label={ariaLabel} {disabled} {onToggle} alwaysVisible />
