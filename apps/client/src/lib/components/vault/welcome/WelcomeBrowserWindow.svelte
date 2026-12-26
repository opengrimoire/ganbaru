<script lang="ts" module>
  /** The window's frame, matching the other welcome scenes, and the heights of its bars, in logical pixels. */
  export const BROWSER_BEZEL = 6;
  export const BROWSER_TABS_H = 28;
  export const BROWSER_ADDRESS_H = 32;
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Menu from "@lucide/svelte/icons/menu";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import DefaultThemePalette from "$lib/components/ui/DefaultThemePalette.svelte";
  import { BUILD_PLATFORM } from "$lib/platform";

  /** A plain browser window for the scenes that happen in one, with the scene's own tabs, toolbar button, and page. */
  let { width, height, tabs, toolbar, children }: {
    width: number;
    height: number;
    tabs: Snippet;
    /** What stands between the address and the browser's menu. */
    toolbar?: Snippet;
    children: Snippet;
  } = $props();

  /** The spacing and corner tokens in pixels, since WebKit leaves rem lengths out of the scene's zoom. */
  const PIXEL_TOKENS = "--spacing: 4px; --radius: 8px; --radius-2xl: 16px; --radius-3xl: 24px;";
  /** Apple's windows keep their controls on the left; other systems keep them on the right. */
  const CONTROLS_LEADING = BUILD_PLATFORM === "macos" || BUILD_PLATFORM === "ios";
</script>

{#snippet controls()}
  <span class="flex h-6 shrink-0 items-center gap-1 px-1">
    {#each [0, 1, 2] as index (index)}<span class="size-2 rounded-full bg-foreground/15"></span>{/each}
  </span>
{/snippet}

<div
  class="rounded-3xl bg-foreground/6"
  style={PIXEL_TOKENS}
  style:padding={`${BROWSER_BEZEL}px`}
  style:width={`${width}px`}
  style:height={`${height}px`}
>
  <DefaultThemePalette>
    <div
      class="relative flex flex-col overflow-hidden rounded-2xl bg-background text-foreground"
      style:width={`${width - 2 * BROWSER_BEZEL}px`}
      style:height={`${height - 2 * BROWSER_BEZEL}px`}
    >
      <div class="flex shrink-0 items-end gap-1 bg-foreground/5 px-1.5" style:height={`${BROWSER_TABS_H}px`}>
        {#if CONTROLS_LEADING}{@render controls()}{/if}
        {@render tabs()}
        <span class="mb-0.5 grid size-5 shrink-0 place-items-center text-muted-foreground"><Plus size={12} strokeWidth={1.8} /></span>
        <span class="flex-1"></span>
        {#if !CONTROLS_LEADING}{@render controls()}{/if}
      </div>

      <div
        class="flex shrink-0 items-center gap-2 border-b border-border px-2.5 text-muted-foreground"
        style:height={`${BROWSER_ADDRESS_H}px`}
      >
        <ArrowLeft size={12} strokeWidth={1.8} class="shrink-0" />
        <ArrowRight size={12} strokeWidth={1.8} class="shrink-0 opacity-50" />
        <RotateCw size={11} strokeWidth={1.8} class="shrink-0" />
        <span class="flex h-5 min-w-0 flex-1 items-center rounded-full bg-foreground/6 px-2.5">
          <span class="h-1.5 w-28 rounded-full bg-foreground/20"></span>
        </span>
        {@render toolbar?.()}
        <Menu size={12} strokeWidth={1.8} class="shrink-0" />
      </div>

      {@render children()}
    </div>
  </DefaultThemePalette>
</div>
