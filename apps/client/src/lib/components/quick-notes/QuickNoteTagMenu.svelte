<script lang="ts">
  import { onMount, tick } from "svelte";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash";
  import type { EventColor } from "$lib/calendar/types";
  import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
  import { SWATCH_GRID_POINTER, SWATCH_GRID_TOUCH, swatchGridMaxColumns, swatchGridWidthRem } from "$lib/color/swatch-grid";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import type { QuickNoteBackground } from "$lib/quick-notes/types";
  import { activateModalFocus } from "$lib/modal-focus";
  import { sheetSurfaceStyle } from "$lib/components/ui/sheet-surface";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import type { Theme } from "$lib/themes";
  import { portal } from "$lib/utils/portal";
  import { pickMenuPosition } from "$lib/utils/select-popover-position";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import QuickNoteBackgroundGrid from "./QuickNoteBackgroundGrid.svelte";

  /**
   * The menu of a Quick notes view: rename and delete actions when they apply, and a palette for its color, and the
   * background designs when `onBackground` is given. It opens against `anchor` without covering it, or as a bottom sheet
   * on phones. It takes the Quick notes panel color like every other color panel, so swatches read against a neutral surface.
   */
  let {
    anchor,
    host = null,
    label,
    colorLabel,
    color,
    theme,
    onColor,
    background = null,
    backgroundLabel,
    onBackground,
    onRename,
    onDelete,
    onClose,
    mobileLayout = false,
  }: {
    anchor: HTMLElement | null;
    /** The floating list `anchor` sits in, which the menu then opens beside. */
    host?: HTMLElement | null;
    /** Names the menu. */
    label: string;
    /** Titles the palette group. */
    colorLabel: string;
    color: EventColor;
    theme: Theme;
    onColor: (color: EventColor) => void;
    background?: QuickNoteBackground | null;
    /** Titles the background group; defaults to the shared background label. */
    backgroundLabel?: string;
    /** Offers background designs below the colors; the menu then stays open after a pick, so both can change. */
    onBackground?: (background: QuickNoteBackground | null) => void;
    onRename?: () => void;
    onDelete?: () => void;
    /** Closes the menu; `restoreFocus` is false when the chosen action places focus itself. */
    onClose: (restoreFocus: boolean) => void;
    mobileLayout?: boolean;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  let menu = $state<HTMLDivElement | null>(null);
  let position = $state.raw<{ left: number; top: number; maxHeight: number } | null>(null);
  const swatchWidthRem = $derived(swatchGridWidthRem(
    swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length),
    mobileLayout ? SWATCH_GRID_TOUCH : SWATCH_GRID_POINTER,
  ));

  function place(): void {
    if (!anchor || !menu) return;
    position = pickMenuPosition(
      anchor.getBoundingClientRect(),
      { width: FLOATING_WIDTH.sm, height: menu.scrollHeight + menu.offsetHeight - menu.clientHeight },
      { width: window.innerWidth, height: window.innerHeight },
      host?.getBoundingClientRect() ?? null,
    );
  }

  /** The first action, or the current color when the menu has only the palette. */
  function initialFocus(): HTMLElement | null {
    return menu?.querySelector<HTMLElement>("[data-tag-menu-action]")
      ?? menu?.querySelector<HTMLElement>("[aria-checked='true']")
      ?? null;
  }

  function act(action: (() => void) | undefined): void {
    onClose(false);
    action?.();
  }

  function chooseColor(next: EventColor): void {
    if (!onBackground) onClose(true);
    if (next !== color) onColor(next);
  }

  function chooseBackground(next: QuickNoteBackground | null): void {
    if (next !== background) onBackground?.(next);
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    onClose(true);
  }

  const menuStyle = $derived(mobileLayout
    ? "left: calc(var(--visual-viewport-offset-left) + var(--safe-area-left) + 0.5rem); right: calc(var(--safe-area-right) + 0.5rem); bottom: calc(var(--keyboard-inset) + var(--safe-area-bottom) + 0.5rem); max-width: 32rem; max-height: calc(var(--visual-viewport-height) - var(--safe-area-top) - var(--safe-area-bottom) - 1rem); margin-inline: auto;"
    : position
      ? `left: ${position.left}px; top: ${position.top}px; max-height: ${position.maxHeight}px;`
      : "left: 0; top: 0; visibility: hidden;");

  onMount(() => {
    void tick().then(place);
    const deactivateBack = mobileLayout
      ? mobileBackStack.activate({ handle: () => onClose(true) })
      : () => undefined;
    const deactivateFocus = menu ? activateModalFocus(menu, initialFocus()) : () => undefined;
    window.addEventListener("keydown", handleKeydown, true);
    return () => {
      deactivateBack();
      deactivateFocus();
      window.removeEventListener("keydown", handleKeydown, true);
    };
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div use:portal class="fixed inset-0 z-90" aria-hidden="true" onclick={() => onClose(true)}></div>
<div
  bind:this={menu}
  use:portal
  class="surface-floating fixed z-100 flex flex-col overflow-y-auto overscroll-contain {mobileLayout ? "" : "w-floating-sm"}"
  style="{sheetSurfaceStyle({ background: "var(--cal-bg)" })}; {menuStyle}"
  role="menu"
  tabindex="-1"
  aria-label={label}
>
  <div class="surface-floating-body flex flex-col">
    {#if onRename}
      <button type="button" role="menuitem" class="menu-item" data-tag-menu-action onclick={() => act(onRename)}>
        <Pencil strokeWidth={1.5} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.rename")}</span>
      </button>
      <hr class="menu-separator" />
    {/if}
    <div class="menu-label">{colorLabel}</div>
    <div class="px-2 pt-1 pb-2">
      <ColorSwatchGrid
        selected={color}
        {theme}
        resolveColor={getQuickNoteColor}
        label={colorLabel}
        swatchLabel={(_entry, index) => `${colorLabel} ${index + 1}`}
        touch={mobileLayout}
        onSelect={chooseColor}
        inMenu
      />
    </div>
    {#if onBackground}
      <div class="menu-label">{backgroundLabel ?? t("quickNotes.appearance.background")}</div>
      <div class="px-2 pt-1 pb-2">
        <QuickNoteBackgroundGrid
          selected={background}
          colors={getQuickNoteColor(color, theme)}
          widthRem={swatchWidthRem}
          onSelect={chooseBackground}
        />
      </div>
    {/if}
    {#if onDelete}
      <hr class="menu-separator" />
      <button type="button" role="menuitem" class="menu-item menu-item-destructive" onclick={() => act(onDelete)}>
        <Trash2 strokeWidth={1.5} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.delete")}</span>
      </button>
    {/if}
  </div>
</div>
