<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Palette from "@lucide/svelte/icons/palette";
  import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
  import type { EventColor } from "$lib/calendar/types";
  import { SWATCH_GRID_POINTER, swatchGridMaxColumns, swatchGridWidthRem } from "$lib/color/swatch-grid";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { resolveCalendarTokens, type Theme } from "$lib/themes";
  import { portal } from "$lib/utils/portal";

  /** Padding of the pointer palette surface in rem, matching its `p-2` class. */
  const PALETTE_PADDING_REM = 0.5;
  const PALETTE_EDGE_PX = 8;
  /** Border width on each side of the floating surface. */
  const PALETTE_BORDER_PX = 1;

  let {
    color,
    theme,
    onSelect,
    label,
    buttonClass = "",
    mobileLayout = false,
    open = $bindable(false),
    trigger,
    onClosed,
  }: {
    color: EventColor;
    theme: Theme;
    onSelect: (color: EventColor) => void;
    /** Names the button and the palette; defaults to the note color label. */
    label?: string;
    buttonClass?: string;
    mobileLayout?: boolean;
    /** Whether the palette is showing, bindable so a host can tell focus moving into it from focus leaving. */
    open?: boolean;
    /** Button content in place of the palette icon. */
    trigger?: Snippet;
    /** Runs after the palette closes instead of focusing the button, so a host can return focus elsewhere. */
    onClosed?: () => void;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  let button = $state<HTMLButtonElement | null>(null);
  let palette = $state<HTMLDivElement | null>(null);
  let palettePosition = $state({ left: PALETTE_EDGE_PX, top: PALETTE_EDGE_PX });
  const resolvedLabel = $derived(label ?? t("quickNotes.action.color"));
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
    const belowTop = rect.bottom + offset;
    const aboveTop = rect.top - height - offset;
    const top = belowTop + height + PALETTE_EDGE_PX <= window.innerHeight
      ? belowTop
      : Math.max(PALETTE_EDGE_PX, aboveTop);
    palettePosition = { left, top };
  }

  async function openPicker(): Promise<void> {
    if (!button) return;
    computePalettePosition();
    open = true;
    await tick();
    computePalettePosition();
  }

  function closePicker(): void {
    open = false;
    void tick().then(() => {
      if (onClosed) onClosed();
      else button?.focus();
    });
  }

  function choose(next: EventColor): void {
    onSelect(next);
    closePicker();
  }

  function handlePickerKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    closePicker();
  }

  const paletteStyle = $derived(mobileLayout
    ? `
      left: calc(var(--visual-viewport-offset-left) + var(--safe-area-left) + 0.5rem);
      right: calc(var(--safe-area-right) + 0.5rem);
      bottom: calc(var(--keyboard-inset) + var(--safe-area-bottom) + 0.5rem);
      max-width: 30rem;
      max-height: calc(var(--visual-viewport-height) - var(--safe-area-top) - var(--safe-area-bottom) - 1rem);
      margin-inline: auto;
      background-color: ${pickerBg};
      color: ${pickerText};
    `
    : `
      left: ${palettePosition.left}px;
      top: ${palettePosition.top}px;
      max-width: calc(100vw - ${PALETTE_EDGE_PX * 2}px);
      background-color: ${pickerBg};
      color: ${pickerText};
    `);

  $effect(() => {
    if (!open) return;
    const deactivateBack = mobileLayout
      ? mobileBackStack.activate({ handle: closePicker })
      : () => undefined;
    const deactivateFocus = palette
      ? activateModalFocus(palette)
      : () => undefined;
    window.addEventListener("keydown", handlePickerKeydown, true);
    return () => {
      deactivateBack();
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
  title={resolvedLabel}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => { if (open) closePicker(); else void openPicker(); }}
>
  {#if trigger}{@render trigger()}{:else}<Palette class="size-4" strokeWidth={1.5} aria-hidden="true" />{/if}
</button>

{#if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div use:portal class="fixed inset-0 z-90" aria-hidden="true" onclick={closePicker}></div>
  <div
    bind:this={palette}
    use:portal
    class={mobileLayout ? "surface-floating fixed z-100 overflow-y-auto overscroll-contain p-2" : "surface-floating fixed z-100 p-2"}
    style={paletteStyle}
    role="dialog"
    aria-modal="true"
    aria-label={resolvedLabel}
    tabindex="-1"
  >
    <ColorSwatchGrid
      selected={color}
      {theme}
      label={resolvedLabel}
      swatchLabel={(_entry, index) => `${resolvedLabel} ${index + 1}`}
      touch={mobileLayout}
      onSelect={choose}
    />
  </div>
{/if}
