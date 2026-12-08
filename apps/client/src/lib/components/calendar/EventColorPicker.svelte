<script lang="ts">
  import { tick } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import { FALLBACK_COLOR_INDEX, type EventColor } from "$lib/calendar/types";
  import { EVENT_COLOR_OPTIONS, getEventColor } from "$lib/calendar/utils";
  import {
    SWATCH_GRID_POINTER,
    SWATCH_GRID_TOUCH,
    swatchGridMaxColumns,
    swatchGridWidthRem,
  } from "$lib/color/swatch-grid";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { resolveCalendarTokens, type Theme } from "$lib/themes";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import { pickRoomierHorizontalAlign } from "$lib/utils/select-popover-position";

  const { t } = getLocalization();
  /** Padding of the palette surface in rem, matching its `p-2` class. */
  const PALETTE_PADDING_REM = 0.5;
  const PALETTE_EDGE_PX = 8;
  /** Border width on each side of the floating surface. */
  const PALETTE_BORDER_PX = 1;

  let {
    color,
    theme,
    onSelect,
    ariaLabel,
    displayLabel = false,
    mobileLayout = false,
    closeOnPick = false,
    readOnly = false,
    class: className = "",
    buttonClass = "",
  }: {
    color: EventColor | undefined;
    theme: Theme;
    onSelect: (color: EventColor | undefined) => void;
    ariaLabel?: string;
    displayLabel?: boolean;
    mobileLayout?: boolean;
    /** Closes the palette as a swatch is picked by pointer, which keyboard picks and the touch layout always do. */
    closeOnPick?: boolean;
    /** Opens the palette to show the selected color without changing it; a pick only closes the palette. */
    readOnly?: boolean;
    class?: string;
    buttonClass?: string;
  } = $props();

  const mobileBackStack = getMobileBackStack();
  let open = $state(false);
  let buttonEl: HTMLButtonElement | undefined = $state();
  let paletteEl: HTMLDivElement | undefined = $state();
  let swatchGrid: ColorSwatchGrid | undefined = $state();
  let palettePosition = $state({ left: PALETTE_EDGE_PX, top: PALETTE_EDGE_PX });
  const swatchMetrics = $derived(mobileLayout ? SWATCH_GRID_TOUCH : SWATCH_GRID_POINTER);

  const selectedColor = $derived(color ?? FALLBACK_COLOR_INDEX);
  const colorEntry = $derived(getEventColor(color, theme));
  const buttonLabel = $derived(t("calendar.color.eventColorNumber", selectedColor + 1));
  const calendarTokens = $derived(resolveCalendarTokens(theme));
  const pickerBg = $derived(calendarTokens["--cal-bg"]);
  const pickerText = $derived(calendarTokens["--cal-time-label"]);

  function rootRemPx(): number {
    const fontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(fontSize) && fontSize > 0 ? fontSize : 16;
  }

  /** The palette's laid-out size, or its expected size before it has laid out. */
  function paletteSizePx(): { width: number; height: number } {
    if (paletteEl && paletteEl.offsetWidth > 0 && paletteEl.offsetHeight > 0) {
      return { width: paletteEl.offsetWidth, height: paletteEl.offsetHeight };
    }
    const rem = rootRemPx();
    const columns = swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length);
    const rows = Math.ceil(EVENT_COLOR_OPTIONS.length / columns);
    const chrome = PALETTE_PADDING_REM * rem * 2 + PALETTE_BORDER_PX * 2;
    return {
      width: swatchGridWidthRem(columns, swatchMetrics) * rem + chrome,
      height: rows * swatchMetrics.swatchRem * rem + Math.max(0, rows - 1) * swatchMetrics.gapRem * rem + chrome,
    };
  }

  function computePalettePosition(): void {
    if (!buttonEl) return;
    const rect = buttonEl.getBoundingClientRect();
    const { width, height } = paletteSizePx();
    const rem = rootRemPx();
    const offset = PALETTE_PADDING_REM / 2 * rem;
    const maxLeft = Math.max(PALETTE_EDGE_PX, window.innerWidth - width - PALETTE_EDGE_PX);
    const preferredLeft = !displayLabel
      ? rect.right - width + offset
      : pickRoomierHorizontalAlign(rect, 0, window.innerWidth) === "end"
        ? rect.right - width
        : rect.left;
    const left = Math.min(Math.max(PALETTE_EDGE_PX, preferredLeft), maxLeft);
    const belowTop = rect.bottom + offset;
    const aboveTop = rect.top - height - offset;
    const fitsBelow = belowTop + height + PALETTE_EDGE_PX <= window.innerHeight;
    const fitsAbove = aboveTop >= PALETTE_EDGE_PX;
    const top = fitsBelow
      ? belowTop
      : fitsAbove
        ? aboveTop
        : Math.max(PALETTE_EDGE_PX, window.innerHeight - height - PALETTE_EDGE_PX);
    palettePosition = { left, top };
  }

  async function focusButton() {
    await tick();
    buttonEl?.focus();
  }

  function openPalette(source: "keyboard" | "pointer") {
    computePalettePosition();
    open = true;
    void tick().then(() => {
      computePalettePosition();
      if (source === "keyboard") swatchGrid?.focusSelected();
    });
  }

  function closePalette(source: "keyboard" | "pointer") {
    open = false;
    if (source === "keyboard") void focusButton();
  }

  function togglePalette() {
    if (open) closePalette("pointer");
    else openPalette("pointer");
  }

  function selectColor(nextColor: EventColor, source: "keyboard" | "pointer"): void {
    if (readOnly) {
      closePalette(source);
      return;
    }
    if (color !== nextColor) onSelect(nextColor);
    if (source === "keyboard" || mobileLayout || closeOnPick) closePalette(source);
  }

  function handleButtonKeydown(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    e.stopPropagation();
    openPalette("keyboard");
  }

  /**
   * The backdrop closes on click rather than on press. Removing it on press would deliver the
   * following click to whatever lies beneath, so a tap on the trigger would reopen the palette.
   */
  function handleBackdropPointerDown(event: PointerEvent): void {
    event.stopPropagation();
  }

  function handleBackdropClick(event: MouseEvent): void {
    event.stopPropagation();
    closePalette("pointer");
  }

  $effect(() => {
    if (!open) return;
    function handleResize(): void {
      computePalettePosition();
    }
    function handleScroll(event: Event): void {
      const target = event.target;
      if (target instanceof Node && paletteEl?.contains(target)) return;
      closePalette("pointer");
    }
    window.addEventListener("resize", handleResize);
    window.addEventListener("scroll", handleScroll, true);
    return () => {
      window.removeEventListener("resize", handleResize);
      window.removeEventListener("scroll", handleScroll, true);
    };
  });

  $effect(() => {
    if (!open || !mobileLayout) return;
    const deactivateBack = mobileBackStack.activate({
      handle: () => closePalette("keyboard"),
    });
    const deactivateFocus = paletteEl
      ? activateModalFocus(paletteEl)
      : () => undefined;
    return () => {
      deactivateBack();
      deactivateFocus();
    };
  });

  const paletteStyle = $derived(`
    left: ${palettePosition.left}px;
    top: ${palettePosition.top}px;
    max-width: calc(100vw - ${PALETTE_EDGE_PX * 2}px);
    max-height: calc(100dvh - ${PALETTE_EDGE_PX * 2}px);
    background-color: ${pickerBg};
    color: ${pickerText};
  `);
</script>

<div class={cn("relative flex items-center", displayLabel && "min-w-0", className)}>
  <button
    type="button"
    bind:this={buttonEl}
    onclick={togglePalette}
    onkeydown={handleButtonKeydown}
    class={displayLabel
      ? cn("flex w-full max-w-full items-center justify-between gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[0.8rem] font-medium text-foreground transition-colors hover:bg-accent/60 dark:bg-transparent", mobileLayout ? "h-12" : "h-(--control-height)", buttonClass)
      : cn(mobileLayout ? "flex size-12 shrink-0 items-center justify-center rounded-xl active:bg-accent" : "size-4.5 shrink-0 rounded-sm", buttonClass)}
    style={!displayLabel && !mobileLayout ? `background-color: ${colorEntry.bg};` : undefined}
    aria-label={ariaLabel ?? t("calendar.color.eventColor")}
    aria-haspopup="dialog"
    aria-expanded={open}
    data-app-tooltip-disabled="true"
  >
    {#if displayLabel}
      <span class="flex min-w-0 items-center gap-2">
        <span
          class="h-3.5 w-3.5 shrink-0 rounded-[3px] border border-transparent"
          style="background-color: {colorEntry.bg};"
          aria-hidden="true"
        ></span>
        <span class="truncate">{buttonLabel}</span>
      </span>
      <ChevronDown
        size={13}
        strokeWidth={2}
        class={cn("shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
      />
    {:else if mobileLayout}
      <span
        class="size-5 rounded-md border border-border"
        style="background-color: {colorEntry.bg};"
        aria-hidden="true"
      ></span>
    {/if}
  </button>
  {#if open}
    <div
      use:portal
      role="presentation"
      aria-hidden="true"
      class="fixed inset-0 z-90"
      data-app-floating-surface
      onpointerdown={handleBackdropPointerDown}
      onclick={handleBackdropClick}
    ></div>
    <div
      bind:this={paletteEl}
      use:portal
      data-app-floating-surface
      class={cn(
        "surface-floating fixed z-100 p-2",
        mobileLayout && "overflow-y-auto overscroll-contain",
      )}
      style={paletteStyle}
      role="dialog"
      aria-modal={mobileLayout ? "true" : undefined}
      aria-label={ariaLabel ?? t("calendar.color.eventColor")}
      tabindex="-1"
    >
      <ColorSwatchGrid
        bind:this={swatchGrid}
        selected={selectedColor}
        {theme}
        label={ariaLabel ?? t("calendar.color.eventColor")}
        swatchLabel={(_option, index) => ariaLabel ? `${ariaLabel} ${index + 1}` : t("calendar.color.selectEventColor", index + 1)}
        touch={mobileLayout}
        onSelect={selectColor}
        onEscape={() => closePalette("keyboard")}
      />
    </div>
  {/if}
</div>
