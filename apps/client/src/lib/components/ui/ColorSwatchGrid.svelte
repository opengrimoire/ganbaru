<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import type { EventColor } from "$lib/calendar/types";
  import { moveRovingIndex } from "$lib/calendar/event-panel-utils";
  import { EVENT_COLOR_OPTIONS, getEventColor, type ColorEntry } from "$lib/calendar/utils";
  import {
    SWATCH_GRID_POINTER,
    SWATCH_GRID_TOUCH,
    fitSwatchGridColumns,
    swatchGridMaxColumns,
    swatchGridWidthRem,
    swatchGridFillMaxWidthRem,
  } from "$lib/color/swatch-grid";
  import { focusFromKeyboard } from "$lib/modal-focus";
  import type { Theme } from "$lib/themes";
  import { cn } from "$lib/utils";

  /**
   * The palette as rows of round swatches with a check on the current color, shared by every palette color picker.
   * It prefers a short horizontal block of four rows and drops columns only when its host is too narrow. Arrow keys,
   * Home, and End move focus between swatches; Enter or Space picks the focused one.
   */
  let {
    selected,
    theme,
    label,
    swatchLabel,
    onSelect,
    onEscape,
    colors = EVENT_COLOR_OPTIONS,
    resolveColor = getEventColor,
    touch = false,
    fill = false,
    inMenu = false,
    disabled = false,
    class: className = "",
  }: {
    /** The current color, or none for a choice outside the palette, such as an automatic color. */
    selected: EventColor | null | undefined;
    theme: Theme;
    /** Names the group of swatches. */
    label: string;
    /** Names one swatch for assistive technology. */
    swatchLabel: (color: EventColor, index: number) => string;
    /** Runs when a swatch is picked, with whether the keyboard or a pointer picked it. */
    onSelect: (color: EventColor, source: "keyboard" | "pointer") => void;
    /** Runs on Escape from a swatch; without it, Escape reaches the host. */
    onEscape?: () => void;
    colors?: readonly EventColor[];
    /** Resolves the paint of a swatch; a surface that shows its colors muted passes its own, so a swatch matches the result. */
    resolveColor?: (color: EventColor, theme: Theme) => ColorEntry;
    /** Uses swatches sized for touch. */
    touch?: boolean;
    /** Grows the swatches to fill the host width, up to a cap, instead of keeping their preferred size. */
    fill?: boolean;
    /** Marks the swatches as radio items of the menu that holds the grid. */
    inMenu?: boolean;
    disabled?: boolean;
    /** Classes for the grid; padding belongs on a wrapper, because the grid's own width is the swatch row's width. */
    class?: string;
  } = $props();

  const metrics = $derived(touch ? SWATCH_GRID_TOUCH : SWATCH_GRID_POINTER);
  const maxColumns = $derived(swatchGridMaxColumns(colors.length));
  let measuredColumns = $state<number | null>(null);
  const columns = $derived(measuredColumns ?? maxColumns);
  let grid = $state<HTMLDivElement | undefined>();
  let focusIndex = $state<number | null>(null);
  const selectedIndex = $derived(selected == null ? -1 : colors.indexOf(selected));
  /** The swatch that takes Tab focus: the focused one, else the current color, else the first. */
  const tabIndexTarget = $derived(focusIndex ?? (selectedIndex >= 0 ? selectedIndex : 0));

  function rootRemPx(): number {
    const fontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(fontSize) && fontSize > 0 ? fontSize : 16;
  }

  $effect(() => {
    const node = grid;
    const { minSwatchRem, gapRem } = metrics;
    const count = colors.length;
    const preferred = maxColumns;
    if (!node || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      const rem = rootRemPx();
      const fitted = fitSwatchGridColumns({
        count,
        maxColumns: preferred,
        availablePx: node.clientWidth,
        minSwatchPx: minSwatchRem * rem,
        gapPx: gapRem * rem,
      });
      measuredColumns = fitted === preferred ? null : fitted;
    };
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    measure();
    return () => observer.disconnect();
  });

  /** Moves focus to the current color's swatch, or the first swatch when the current color is outside the palette. */
  export function focusSelected(): void {
    focusSwatch(selectedIndex >= 0 ? selectedIndex : 0);
  }

  function focusSwatch(index: number): void {
    focusFromKeyboard(grid?.querySelector<HTMLButtonElement>(`[data-color-index="${index}"]`));
  }

  function handleKeydown(event: KeyboardEvent, index: number): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (event.key === "Escape") {
      if (!onEscape) return;
      event.preventDefault();
      event.stopPropagation();
      onEscape();
      return;
    }
    const next = moveRovingIndex({
      currentIndex: index,
      itemCount: colors.length,
      key: event.key,
      orientation: "grid",
      columns,
    });
    if (next === index || next < 0) return;
    event.preventDefault();
    event.stopPropagation();
    focusIndex = next;
    focusSwatch(next);
  }
</script>

<div
  bind:this={grid}
  class={cn("color-swatch-grid mx-auto grid max-w-full justify-center", className)}
  style:width={fill ? "100%" : `${swatchGridWidthRem(maxColumns, metrics)}rem`}
  style:max-width={fill ? `${swatchGridFillMaxWidthRem(maxColumns)}rem` : undefined}
  style:grid-template-columns={`repeat(${columns}, minmax(0, ${fill ? "1fr" : `${metrics.swatchRem}rem`}))`}
  style:gap={`${metrics.gapRem}rem`}
  role="group"
  aria-label={label}
>
  {#each colors as color, index (color)}
    {@const entry = resolveColor(color, theme)}
    {@const picked = color === selected}
    <button
      type="button"
      class="color-swatch flex aspect-square w-full items-center justify-center rounded-full focus:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
      style:background-color={entry.bg}
      style:color={entry.text}
      data-color-index={index}
      tabindex={tabIndexTarget === index ? 0 : -1}
      {disabled}
      aria-label={swatchLabel(color, index)}
      role={inMenu ? "menuitemradio" : undefined}
      aria-checked={inMenu ? picked : undefined}
      aria-pressed={inMenu ? undefined : picked}
      data-app-tooltip-disabled="true"
      data-app-tooltip-focus-disabled="true"
      onfocus={() => (focusIndex = index)}
      onkeydown={(event) => handleKeydown(event, index)}
      onclick={(event) => {
        event.stopPropagation();
        onSelect(color, event.detail === 0 ? "keyboard" : "pointer");
      }}
    >
      {#if picked}
        <Check size={touch ? 16 : 12} strokeWidth={2.5} aria-hidden="true" />
      {/if}
    </button>
  {/each}
</div>

<style>
  .color-swatch {
    transition: transform 120ms ease-out;
  }

  @media (hover: hover) {
    .color-swatch:not(:disabled):hover {
      transform: scale(1.12);
    }
  }

  .color-swatch:not(:disabled):active {
    transform: scale(0.92);
  }

  @media (prefers-reduced-motion: reduce) {
    .color-swatch {
      transition: none;
    }
  }
</style>
