<script lang="ts">
  import type { Snippet } from "svelte";
  import { SIDE_DRAWER_PAGE_SHADE, themedSideDrawerPageShadeColor } from "$lib/mobile/side-drawer";
  import { WELCOME_PHONE_AREA_TARGET, WELCOME_PHONE_PAGE_TARGET } from "$lib/vault/welcome-sidebar";
  import { cn } from "$lib/utils";

  /**
   * A phone welcome scene's page with the drawers beside it, drawn as the phone shell draws them: the page and the
   * sidebar move right together, or the page and the tabs move left, from the top of the screen down to the bottom bar, while
   * their shared background turns from the page's color into the drawer's.
   */
  let {
    sidebar,
    sidebarShown = 0,
    tabs,
    tabsShown = 0,
    children,
  }: {
    sidebar: Snippet;
    /** How far the sidebar has come in, from 0 to 1. */
    sidebarShown?: number;
    tabs?: Snippet;
    /** How far the tabs have come in, from 0 to 1. */
    tabsShown?: number;
    children: Snippet;
  } = $props();

  /** The drawers' width, as the phone shell sizes them. */
  const DRAWER_WIDTH = "min(85%, 22rem)";
  /** How far a drawer reaches under the page, so a page edge between two device pixels never shows the canvas beside it. */
  const DRAWER_TUCK = "2px";
  /** That width measured from the drawer itself, as a transform's percentages are. */
  const DRAWER_WIDTH_OF_ITSELF = `(100% - ${DRAWER_TUCK})`;
  const shown = $derived(Math.max(sidebarShown, tabsShown));
  const moved = $derived(shown > 0);
  const shadeColor = $derived(moved ? themedSideDrawerPageShadeColor() : undefined);
  const shift = $derived(sidebarShown - tabsShown);
</script>

{#snippet drawer(content: Snippet, progress: number, end: boolean)}
  <div class={cn("absolute inset-y-0 flex flex-col isolate overflow-hidden bg-(--cal-bg) text-sidebar-foreground", end ? "right-0" : "left-0", progress === 0 && "invisible")} style:width={`calc(${DRAWER_WIDTH} + ${DRAWER_TUCK})`} style:padding-left={end ? DRAWER_TUCK : undefined} style:padding-right={end ? undefined : DRAWER_TUCK} style:transform={progress > 0 && progress < 1 ? `translateX(calc(${DRAWER_WIDTH_OF_ITSELF} * ${(end ? 1 : -1) * (1 - progress)}))` : undefined}>
    <span class="pointer-events-none absolute inset-0 -z-1 bg-sidebar will-change-[opacity]" style:opacity={progress}></span>
    {@render content()}
  </div>
{/snippet}

<div data-cursor={WELCOME_PHONE_AREA_TARGET} class="relative flex min-h-0 flex-1 overflow-hidden">
  {@render drawer(sidebar, sidebarShown, false)}
  {#if tabs}{@render drawer(tabs, tabsShown, true)}{/if}
  <div
    data-cursor={WELCOME_PHONE_PAGE_TARGET}
    class="relative z-1 flex min-w-0 flex-1 flex-col overflow-hidden bg-(--cal-bg)"
    style:transform={shown > 0 ? `translateX(calc(${DRAWER_WIDTH} * ${shift}))` : undefined}
  >
    {@render children()}
    <!-- The page clips its own shade, painted in the same layer, so the shade ends exactly at the page and leaves no line on the drawer. -->
    {#if moved}
      <span class="pointer-events-none absolute inset-y-0 -inset-x-0.5 z-50" style:background-color={shadeColor} style:opacity={SIDE_DRAWER_PAGE_SHADE * shown}></span>
    {/if}
  </div>
</div>
