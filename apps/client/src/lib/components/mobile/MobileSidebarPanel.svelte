<script lang="ts">
  import type { Snippet } from "svelte";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import MobileSideDrawer from "./MobileSideDrawer.svelte";

  /**
   * A sidebar on the phone shell, kept as the start side drawer under the top bar and the view. Its button, or a swipe to
   * the right anywhere on the view unless `swipeOpens` is off, reveals it with its search where the top bar address sits.
   * It opens only while its view is on screen and uncovered, and closes at once when the view is left.
   */
  let {
    open,
    title,
    searchLabel,
    clearSearchLabel,
    swipeOpens = true,
    lazy = false,
    query = $bindable(""),
    onOpen,
    onClose,
    children,
  }: {
    /** Whether the drawer is open or opening. */
    open: boolean;
    /** Names the sidebar. */
    title: string;
    searchLabel: string;
    clearSearchLabel: string;
    /** Whether a swipe opens the sidebar; without it only its owner does, as for a sidebar behind one button. */
    swipeOpens?: boolean;
    /** Renders the sidebar only while it is on screen, so a rarely opened one takes no memory. */
    lazy?: boolean;
    /** The sidebar's search text. */
    query?: string;
    /** Asks the owner to open the drawer, after a swipe opened it. */
    onOpen: () => void;
    /** Asks the owner to close the drawer. */
    onClose: () => void;
    /** The explorer list, plus any menus and dialogs it opens. */
    children: Snippet;
  } = $props();

  const iconStrokeWidth = 1.5;
  const paneShown = getWorkspacePaneShown();
  let anchor = $state<HTMLSpanElement | null>(null);

  /** A new tab or project setup makes the view inert under it, and the drawer stays shut there. */
  function enabled(): boolean {
    return paneShown() && anchor !== null && !anchor.closest("[inert]");
  }
</script>

<span bind:this={anchor} hidden></span>
<MobileSideDrawer side="start" {open} {enabled} {swipeOpens} {lazy} label={title} panelClass="explorer-chrome" {onOpen} {onClose}>
  <!-- The drawer covers the top bar, so its search takes the top bar height and address shape. -->
  <div class="flex h-(--mobile-topbar-h) shrink-0 items-center pr-(--mobile-chrome-inset) pl-2">
    <div class="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-full bg-accent/55 pl-3.5">
      <Search size={18} strokeWidth={iconStrokeWidth} class="shrink-0 opacity-60" aria-hidden="true" />
      <input
        bind:value={query}
        placeholder={searchLabel}
        aria-label={searchLabel}
        class="field-bare h-full pr-3.5 font-medium text-foreground"
      />
      {#if query}
        <button
          type="button"
          class="flex h-full w-10 shrink-0 items-center justify-center rounded-full opacity-60 active:bg-accent"
          aria-label={clearSearchLabel}
          onclick={() => { query = ""; }}
        >
          <X size={18} strokeWidth={iconStrokeWidth} aria-hidden="true" />
        </button>
      {/if}
    </div>
  </div>
  {@render children()}
</MobileSideDrawer>
