<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Palette from "@lucide/svelte/icons/palette";
  import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
  import type { EventColor } from "$lib/calendar/types";
  import { SWATCH_GRID_POINTER, swatchGridFillMaxWidthRem, swatchGridMaxColumns, swatchGridWidthRem } from "$lib/color/swatch-grid";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { setSheetSurface } from "$lib/components/ui/sheet-surface";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { activateModalFocus, captureFocusOrigin } from "$lib/modal-focus";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import type { QuickNoteBackground } from "$lib/quick-notes/types";
  import { resolveCalendarTokens, type Theme } from "$lib/themes";
  import { portal } from "$lib/utils/portal";
  import { pickFixedPopoverTop, type PopoverSide } from "$lib/utils/select-popover-position";
  import QuickNoteBackgroundGrid from "./QuickNoteBackgroundGrid.svelte";

  /** Padding of the pointer palette surface in rem, matching its `p-2` class. */
  const PALETTE_PADDING_REM = 0.5;
  const PALETTE_EDGE_PX = 8;
  /** Border width on each side of the floating surface. */
  const PALETTE_BORDER_PX = 1;

  let {
    color,
    theme,
    onSelect,
    background = null,
    onSelectBackground,
    label,
    shortcut,
    buttonClass = "",
    mobileLayout = false,
    side = "below",
    open = $bindable(false),
    trigger,
    onClosed,
  }: {
    color: EventColor;
    theme: Theme;
    onSelect: (color: EventColor) => void;
    /** The note background, shown as a second section when {@link onSelectBackground} is given. */
    background?: QuickNoteBackground | null;
    /** Offers background designs below the colors; the picker then stays open after a pick, so both can change. */
    onSelectBackground?: (background: QuickNoteBackground | null) => void;
    /** Names the button and the palette; defaults to the note color label, or the color and background label. */
    label?: string;
    /** The shortcut that opens the palette, which the tooltip shows. */
    shortcut?: string;
    buttonClass?: string;
    mobileLayout?: boolean;
    /** The side of the button the floating panel opens on while it fits there. */
    side?: PopoverSide;
    /** Whether the palette is showing, bindable so a host can tell focus moving into it from focus leaving. */
    open?: boolean;
    /** Button content in place of the palette icon. */
    trigger?: Snippet;
    /** Runs after the palette closes instead of focusing the button, so a host can return focus elsewhere. */
    onClosed?: () => void;
  } = $props();

  const { t } = getLocalization();
  let button = $state<HTMLButtonElement | null>(null);
  let palette = $state<HTMLDivElement | null>(null);
  let returnToOrigin: (() => void) | null = null;
  let palettePosition = $state({ left: PALETTE_EDGE_PX, top: PALETTE_EDGE_PX });
  const withBackgrounds = $derived(onSelectBackground !== undefined);
  const resolvedLabel = $derived(
    label ?? (withBackgrounds ? t("quickNotes.appearance.label") : t("quickNotes.action.color")),
  );
  const colorLabel = $derived(withBackgrounds ? t("quickNotes.appearance.color") : resolvedLabel);
  const swatchColumns = swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length);
  // On phones the grids fill the sheet width, so the swatches grow with it up to a cap.
  const swatchWidthRem = $derived(mobileLayout ? swatchGridFillMaxWidthRem(swatchColumns) : swatchGridWidthRem(swatchColumns, SWATCH_GRID_POINTER));
  // The sheet takes the Quick notes panel colors, even when a note editor opened it, so swatches read against a neutral surface.
  setSheetSurface(() => ({ background: "var(--cal-bg)" }));
  const calendarTokens = $derived(resolveCalendarTokens(theme));
  const pickerBg = $derived(calendarTokens["--cal-bg"]);
  const pickerText = $derived(calendarTokens["--cal-time-label"]);

  function rootRemPx(): number {
    const fontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(fontSize) && fontSize > 0 ? fontSize : 16;
  }

  /** The palette's laid-out size, or its expected size before it has laid out. */
  function paletteSizePx(): { width: number; height: number } {
    if (palette && palette.offsetWidth > 0 && palette.offsetHeight > 0) {
      return { width: palette.offsetWidth, height: palette.offsetHeight };
    }
    const rem = rootRemPx();
    const columns = swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length);
    const rows = Math.ceil(EVENT_COLOR_OPTIONS.length / columns);
    const chrome = PALETTE_PADDING_REM * rem * 2 + PALETTE_BORDER_PX * 2;
    return {
      width: swatchGridWidthRem(columns, SWATCH_GRID_POINTER) * rem + chrome,
      height: rows * SWATCH_GRID_POINTER.swatchRem * rem
        + Math.max(0, rows - 1) * SWATCH_GRID_POINTER.gapRem * rem
        + chrome,
    };
  }

  function computePalettePosition(): void {
    if (!button) return;
    const rect = button.getBoundingClientRect();
    const { width, height } = paletteSizePx();
    const rem = rootRemPx();
    const offset = PALETTE_PADDING_REM / 2 * rem;
    const maxLeft = Math.max(PALETTE_EDGE_PX, window.innerWidth - width - PALETTE_EDGE_PX);
    const left = Math.min(
      Math.max(PALETTE_EDGE_PX, rect.right - width + offset),
      maxLeft,
    );
    const top = pickFixedPopoverTop(rect, height, window.innerHeight, side, offset, PALETTE_EDGE_PX);
    palettePosition = { left, top };
  }

  async function openPicker(): Promise<void> {
    if (!button) return;
    computePalettePosition();
    open = true;
    await tick();
    computePalettePosition();
  }

  /** Opens the palette for its shortcut; closing it gives the keyboard back to what had it. */
  export function openFromShortcut(): void {
    if (open) return;
    returnToOrigin = captureFocusOrigin();
    void openPicker();
  }

  function closePicker(): void {
    open = false;
    const returnFocus = returnToOrigin;
    returnToOrigin = null;
    void tick().then(() => {
      if (returnFocus) returnFocus();
      else if (onClosed) onClosed();
      else button?.focus();
    });
  }

  function choose(next: EventColor): void {
    onSelect(next);
    if (!withBackgrounds) closePicker();
  }

  function handlePickerKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    closePicker();
  }

  const paletteStyle = $derived(`
      left: ${palettePosition.left}px;
      top: ${palettePosition.top}px;
      max-width: calc(100vw - ${PALETTE_EDGE_PX * 2}px);
      max-height: calc(100vh - ${PALETTE_EDGE_PX * 2}px);
      background-color: ${pickerBg};
      color: ${pickerText};
    `);

  // On phones the bottom sheet owns Back, Escape, and focus.
  $effect(() => {
    if (!open || mobileLayout) return;
    const deactivateFocus = palette
      ? activateModalFocus(palette, null, returnToOrigin !== null)
      : () => undefined;
    window.addEventListener("keydown", handlePickerKeydown, true);
    return () => {
      deactivateFocus();
      window.removeEventListener("keydown", handlePickerKeydown, true);
    };
  });
</script>

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  aria-label={resolvedLabel}
  title={shortcut ? t("common.withShortcut", resolvedLabel, formatShortcut(shortcut)) : resolvedLabel}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => { if (open) closePicker(); else void openPicker(); }}
>
  {#if trigger}{@render trigger()}{:else}<Palette class="size-4" strokeWidth={1.5} aria-hidden="true" />{/if}
</button>

{#snippet content()}
  {#if withBackgrounds}<p class="menu-label px-0.5 pt-0">{colorLabel}</p>{/if}
  <ColorSwatchGrid
    selected={color}
    {theme}
    resolveColor={getQuickNoteColor}
    label={colorLabel}
    swatchLabel={(_entry, index) => `${colorLabel} ${index + 1}`}
    touch={mobileLayout}
    fill={mobileLayout}
    onSelect={choose}
  />
  {#if withBackgrounds && onSelectBackground}
    <p class="menu-label px-0.5 pt-3">{t("quickNotes.appearance.background")}</p>
    <QuickNoteBackgroundGrid
      selected={background}
      colors={getQuickNoteColor(color, theme)}
      widthRem={swatchWidthRem}
      fill={mobileLayout}
      onSelect={onSelectBackground}
    />
  {/if}
{/snippet}

{#if open && mobileLayout}
  <BottomSheet label={resolvedLabel} onClose={closePicker}>
    <div class="min-h-0 overflow-y-auto overscroll-contain px-5 pb-4">{@render content()}</div>
  </BottomSheet>
{:else if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div use:portal class="fixed inset-0 z-90" aria-hidden="true" onclick={closePicker}></div>
  <div
    bind:this={palette}
    use:portal
    class="surface-floating fixed z-100 overflow-y-auto overscroll-contain p-2"
    style={paletteStyle}
    role="dialog"
    aria-modal="true"
    aria-label={resolvedLabel}
    tabindex="-1"
  >
    {@render content()}
  </div>
{/if}
