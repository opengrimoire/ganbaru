<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
  import { provideWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";
  import { trackPaneHiding } from "$lib/workspace-tabs/pane-hiding.svelte";
  import { provideWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";
  import { provideWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";

  let {
    focused,
    scope,
    hidden,
    painted,
    concealed = false,
    order,
    basis,
    onFocus,
    children,
  }: {
    /** Whether window-wide shortcuts act on this pane. */
    focused: boolean;
    /** The set of view stores the view shows through. */
    scope: WorkspacePaneScope;
    /** Whether the pane is off screen: the other pane of a split too narrow for both, or a view kept mounted. */
    hidden: boolean;
    /** Whether the view paints no content surface of its own, so the pane paints it. */
    painted: boolean;
    /** Whether the view still shows the place of another tab, so its content stays unpainted until it shows this one. */
    concealed?: boolean;
    order: number;
    /** Fixed share of the split for the first pane, or null for the pane that takes the rest. */
    basis: string | null;
    onFocus: () => void;
    children: Snippet;
  } = $props();

  let root: HTMLDivElement | undefined = $state();

  provideWorkspacePaneFocus(() => focused && !hidden);
  provideWorkspacePaneScope(() => scope);
  provideWorkspacePaneShown(() => !hidden);

  trackPaneHiding(() => root, () => hidden);

  /** Focus the pane when keyboard navigation moves into it, but not when a view focuses itself after a click. */
  function handleFocusIn(event: FocusEvent): void {
    if (event.target instanceof Element && event.target.matches(":focus-visible")) onFocus();
  }
</script>

<div
  bind:this={root}
  class="workspace-pane relative min-h-0 min-w-0 overflow-hidden rounded-(--content-radius)"
  class:hidden
  class:surface-content={painted || concealed}
  class:workspace-pane-concealed={concealed}
  inert={hidden}
  data-workspace-pane
  style:order
  style:flex={basis === null ? "1 1 0" : `0 0 ${basis}`}
  onpointerdowncapture={onFocus}
  onfocusin={handleFocusIn}
>
  {@render children()}
</div>

<style>
  /* Opacity keeps layout, focus, and scroll positions, which `visibility` and `display` would drop. */
  .workspace-pane-concealed > :global(*) {
    opacity: 0;
  }
</style>
