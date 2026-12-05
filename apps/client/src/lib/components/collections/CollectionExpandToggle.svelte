<script lang="ts">
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * The chevron that opens a collection row's nested rows. It stays visible on a row with children; on any other row it
   * appears on hover, so a first child can be added by opening the row, unless the collection passes `alwaysVisible`.
   */
  let { expanded, hasChildren, label, disabled = false, alwaysVisible = false, onToggle }: {
    expanded: boolean;
    hasChildren: boolean;
    label: string;
    disabled?: boolean;
    /** Shows the chevron on every row, as touch layouts already do. */
    alwaysVisible?: boolean;
    onToggle: () => void;
  } = $props();

  const { t } = getLocalization();
  /** The label names the row for assistive technology; the tooltip only says what a press does. */
  const tooltip = $derived(expanded ? t("collections.selection.collapseTooltip") : t("collections.selection.expandTooltip"));
</script>

<button type="button"
  class={cn(
    "flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground disabled:cursor-not-allowed disabled:opacity-50",
    !alwaysVisible && !hasChildren && !expanded && "[@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover/row:opacity-100 [@media(hover:hover)]:group-has-focus-visible/row:opacity-100",
  )}
  aria-label={label} data-app-tooltip={tooltip} aria-expanded={expanded} {disabled} onclick={onToggle}>
  <ChevronRight class={cn("size-3.5 transition-transform", expanded && "rotate-90")} strokeWidth={1.75} aria-hidden="true" />
</button>
