<script lang="ts">
  import type { Snippet } from "svelte";
  import { cn } from "$lib/utils";

  /**
   * A tab's page in a welcome scene's phone tabs, sized by its parent: the page itself, drawn at its full size and
   * scaled down to cover the card from its top, as the tab switcher covers a card with the image of the tab's page.
   */
  let {
    page,
    pageWidth,
    pageHeight,
    icon,
    class: className = "",
  }: {
    /** Draws the page, or null while the page is not needed yet. */
    page: Snippet | null;
    /** The page's full size in logical pixels. */
    pageWidth: number;
    pageHeight: number;
    /** The tab's icon, shown in the page's corner when the page has no title above it. */
    icon?: Snippet;
    class?: string;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  const scale = $derived(Math.max(width / pageWidth, height / pageHeight));
</script>

<div class={cn("relative min-h-0 min-w-0 overflow-hidden bg-(--cal-bg) text-foreground", className)} bind:clientWidth={width} bind:clientHeight={height}>
  {#if page && scale > 0}
    <div
      class="absolute top-0 left-0 isolate flex origin-top-left flex-col overflow-hidden"
      style:width={`${pageWidth}px`}
      style:height={`${pageHeight}px`}
      style:transform={`translateX(${(width - pageWidth * scale) / 2}px) scale(${scale})`}
    >
      {@render page()}
    </div>
  {/if}
  {#if icon}
    <span class="absolute top-1 left-1 grid size-5 place-items-center rounded-md bg-accent text-foreground">{@render icon()}</span>
  {/if}
</div>
