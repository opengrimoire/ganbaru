<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import ProjectListSelectionButton from "./ProjectListSelectionButton.svelte";

  let {
    title,
    gridTemplate,
    gridMinWidth,
    leadingGridTemplate,
    taskCount,
    allSelected,
    partiallySelected,
    expanded,
    onToggleSelection,
    onToggleExpanded,
  }: {
    title: string;
    gridTemplate: string;
    gridMinWidth: string;
    leadingGridTemplate: string;
    taskCount: number;
    allSelected: boolean;
    partiallySelected: boolean;
    /** Whether the group shows its tasks. */
    expanded: boolean;
    onToggleSelection: () => void;
    onToggleExpanded: () => void;
  } = $props();

  const { t } = getLocalization();
  const collapseLabel = $derived(
    expanded ? t("projects.actions.collapseSection", title) : t("projects.actions.expandSection", title),
  );
  const collapseTooltip = $derived(
    expanded ? t("collections.selection.collapseTooltip") : t("collections.selection.expandTooltip"),
  );
</script>

<div
  class="project-list-divider project-list-sticky-row group/list-group-header grid min-h-(--collection-table-row-height) items-center px-1"
  style={`grid-template-columns: ${gridTemplate}; min-width: ${gridMinWidth};`}
>
  <div
    class="project-list-leading-row grid min-h-(--collection-table-row-height) items-center"
    style={`grid-column: 1 / span 3; grid-template-columns: ${leadingGridTemplate};`}
  >
    <ProjectListSelectionButton
      {allSelected}
      {partiallySelected}
      disabled={taskCount === 0}
      ariaLabel={allSelected
        ? t("projects.actions.unselectTaskGroup", title)
        : t("projects.actions.selectTaskGroup", title)}
      onToggle={onToggleSelection}
    />
    <button
      type="button"
      class="flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      aria-label={collapseLabel}
      aria-expanded={expanded}
      data-app-tooltip={collapseTooltip}
      onclick={onToggleExpanded}
    >
      {#if expanded}
        <ChevronDown size={14} strokeWidth={1.75} />
      {:else}
        <ChevronRight size={14} strokeWidth={1.75} />
      {/if}
    </button>
    <span class="min-w-0 truncate px-2 text-[0.866667rem] font-semibold">
      {title}
    </span>
  </div>
</div>
