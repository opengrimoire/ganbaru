<script lang="ts">
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";

  /** The page area of a tab in the phone's tab switcher: its icon over the page background, sized by its parent. */
  let {
    tab,
    iconSize,
    class: className = "",
  }: {
    tab: WorkspaceTab;
    /** Size of the icon in CSS pixels. */
    iconSize: number;
    class?: string;
  } = $props();
</script>

<div class={["relative grid min-h-0 min-w-0 place-items-center overflow-hidden text-muted-foreground/45", className]} style="background-color: var(--cal-bg);">
  <WorkspaceTabIcon {tab} size={iconSize} strokeWidth={1.3} emojiScale={1.1} />
</div>
