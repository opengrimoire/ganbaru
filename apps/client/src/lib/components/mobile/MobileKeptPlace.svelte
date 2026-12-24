<script lang="ts">
  import type { Snippet } from "svelte";
  import { provideWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";
  import { trackPaneHiding } from "$lib/workspace-tabs/pane-hiding.svelte";
  import { provideWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";

  let {
    place,
    hidden,
    children,
  }: {
    /** The bottom bar place the view belongs to. */
    place: string;
    /** Whether the place is kept mounted off screen, after the phone left it. */
    hidden: boolean;
    children: Snippet;
  } = $props();

  let root: HTMLDivElement | undefined = $state();

  provideWorkspacePaneFocus(() => !hidden);
  provideWorkspacePaneShown(() => !hidden);

  trackPaneHiding(() => root, () => hidden);
</script>

<div bind:this={root} class="h-full" class:hidden inert={hidden} data-workspace-pane data-mobile-place={place}>
  {@render children()}
</div>
