<script lang="ts">
  import type { ComponentProps } from "svelte";
  import WeekView from "$lib/components/calendar/grid/WeekView.svelte";
  import type { WorkspaceShownPane } from "$lib/workspace-tabs/shown-panes";
  import WorkspaceSplitView from "./WorkspaceSplitView.svelte";

  /** Shows the real week view for a Calendar pane and an empty section for any other view. */
  let { panes, keptViewLimit, week }: {
    panes: WorkspaceShownPane[];
    keptViewLimit: number;
    week: ComponentProps<typeof WeekView>;
  } = $props();
</script>

<WorkspaceSplitView
  {panes}
  split={null}
  focusedTabId={panes[0]?.tabId ?? ""}
  onFocusPane={() => undefined}
  onResize={() => undefined}
  {keptViewLimit}
>
  {#snippet content(pane)}
    {#if pane.view === "calendar"}
      <WeekView {...week} />
    {:else}
      <section data-view={pane.view}></section>
    {/if}
  {/snippet}
</WorkspaceSplitView>
