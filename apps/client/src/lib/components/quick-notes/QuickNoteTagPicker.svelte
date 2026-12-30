<script lang="ts">
  import { tick, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Plus from "@lucide/svelte/icons/plus";
  import Tag from "@lucide/svelte/icons/tag";
  import type { EventColor } from "$lib/calendar/types";
  import { EVENT_COLOR_OPTIONS } from "$lib/calendar/utils";
  import { SWATCH_GRID_POINTER, swatchGridMaxColumns, swatchGridWidthRem } from "$lib/color/swatch-grid";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { activateModalFocus, captureFocusOrigin, focusFromKeyboard } from "$lib/modal-focus";
  import { menuFocusIndex } from "$lib/utils/menu-keyboard";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { pickQuickNoteTagColor } from "$lib/quick-notes/tags";
  import { QUICK_NOTE_TAG_NAME_MAX_CHARS, type QuickNoteBackground, type QuickNoteTag } from "$lib/quick-notes/types";
  import type { Theme } from "$lib/themes";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { pickBesidePanelPosition, pickSelectPopoverGeometry, type PopoverSide } from "$lib/utils/select-popover-position";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import { setSheetSurface } from "$lib/components/ui/sheet-surface";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import QuickNoteBackgroundGrid from "./QuickNoteBackgroundGrid.svelte";
  import QuickNoteTagCreateDialog from "$lib/components/quick-notes/QuickNoteTagCreateDialog.svelte";

  let {
    tagId,
    tags,
    theme,
    defaultColor,
    onSelect,
    onCreate,
    shortcut,
    buttonClass = "",
    mobileLayout = false,
    side = "below",
  }: {
    tagId: string | null;
    tags: readonly QuickNoteTag[];
    theme: Theme;
    /** Color of untagged notes, which a new tag avoids. */
    defaultColor: EventColor;
    onSelect: (tagId: string | null) => void;
    /** Creates a tag and resolves to it, or rejects with an error whose message is shown. */
    onCreate: (name: string, color: EventColor, background: QuickNoteBackground | null) => Promise<QuickNoteTag>;
    /** The shortcut that opens the picker, which the tooltip shows. */
    shortcut?: string;
    buttonClass?: string;
    mobileLayout?: boolean;
    /** The side of the button the floating panel opens on while it fits there. */
    side?: PopoverSide;
  } = $props();

  const { t } = getLocalization();
  // The sheet takes the Quick notes panel color, even when a note editor opened it, so tag colors read against a neutral surface.
  setSheetSurface(() => ({ background: "var(--cal-bg)" }));
  let open = $state(false);
  let button = $state<HTMLButtonElement | null>(null);
  let returnToOrigin: (() => void) | null = null;
  let picker = $state<HTMLDivElement | null>(null);
  let anchor: DOMRect | null = null;
  let list = $state<HTMLDivElement | null>(null);
  let position = $state.raw<{ left: number; top: number; maxHeight: number } | null>(null);
  let creating = $state(false);
  /** Whether the phone dialog that names a new tag is open. */
  let createDialogOpen = $state(false);
  let name = $state("");
  let newColor = $state<EventColor>(0);
  let newBackground = $state<QuickNoteBackground | null>(null);
  let busy = $state(false);
  let createError = $state("");
  let nameInput = $state<HTMLInputElement | null>(null);
  let newTagButton = $state<HTMLButtonElement | null>(null);
  /** Whether the panel with the new tag's color and background shows beside the picker. It stays until the tag is saved. */
  let appearanceOpen = $state(false);
  let appearanceButton = $state<HTMLButtonElement | null>(null);
  let appearancePanel = $state<HTMLDivElement | null>(null);
  let appearancePosition = $state({ left: 8, top: 8 });
  /** Counts picker closes, so a save that outlives the picker it started in applies nothing. */
  let pickerSession = 0;

  /** Places the picker against its button, on the roomier side when it does not fit on the given one. */
  function place(): void {
    if (!anchor || !picker || !list || mobileLayout) return;
    position = pickSelectPopoverGeometry({
      triggerRect: anchor,
      boundaryRect: new DOMRect(0, 0, window.innerWidth, window.innerHeight),
      // The tags scroll inside the picker, so its full height is what they need plus everything around them.
      contentHeight: list.scrollHeight + picker.offsetHeight - list.clientHeight,
      contentWidth: FLOATING_WIDTH.sm,
      preferredSide: side,
      gap: 4,
    });
  }

  /** Places the color panel beside the picker, level with the new tag's row. */
  function placeAppearance(): void {
    if (!picker || !appearanceButton || !appearancePanel) return;
    appearancePosition = pickBesidePanelPosition(
      picker.getBoundingClientRect(),
      appearanceButton.getBoundingClientRect().top,
      appearancePanel.getBoundingClientRect(),
      { width: window.innerWidth, height: window.innerHeight },
    );
  }

  async function toggleAppearance(): Promise<void> {
    appearanceOpen = !appearanceOpen;
    await tick();
    placeAppearance();
    nameInput?.focus();
  }

  async function openPicker(): Promise<void> {
    if (!button) return;
    anchor = button.getBoundingClientRect();
    open = true;
    await tick();
    place();
    if (returnToOrigin) focusFromKeyboard(currentRow());
    else currentRow()?.focus();
  }

  /** Opens the picker for its shortcut; closing it gives the keyboard back to what had it. */
  export function openFromShortcut(): void {
    if (open) return;
    returnToOrigin = captureFocusOrigin();
    void openPicker();
  }

  /** The rows the arrow keys step through: no tag, every tag, and the row that names a new one. */
  function rows(): HTMLButtonElement[] {
    const choices = [...(list?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    return newTagButton ? [...choices, newTagButton] : choices;
  }

  /** The row of the assigned tag, or of no tag, where the keyboard starts. */
  function currentRow(): HTMLButtonElement | null {
    return list?.querySelector<HTMLButtonElement>("button[aria-pressed='true']") ?? rows()[0] ?? null;
  }

  function choose(next: string | null): void {
    onSelect(next);
    closePicker();
  }

  function closePicker(): void {
    pickerSession += 1;
    open = false;
    creating = false;
    appearanceOpen = false;
    name = "";
    createError = "";
    const returnFocus = returnToOrigin ?? (() => button?.focus());
    returnToOrigin = null;
    void tick().then(returnFocus);
  }

  async function beginCreate(): Promise<void> {
    if (mobileLayout) {
      createDialogOpen = true;
      return;
    }
    creating = true;
    name = "";
    createError = "";
    newColor = pickQuickNoteTagColor(tags.map((tag) => tag.color), defaultColor);
    newBackground = null;
    await tick();
    place();
    nameInput?.focus();
  }

  function cancelCreate(): void {
    if (busy) return;
    creating = false;
    appearanceOpen = false;
    name = "";
    createError = "";
    void tick().then(() => newTagButton?.focus());
  }

  /**
   * Creates the tag and assigns it, which also closes the picker.
   * A picker closed while saving, including by choosing another tag, keeps the created tag unassigned.
   */
  async function submitCreate(): Promise<void> {
    const value = name.trim();
    if (!value || busy) return;
    const session = pickerSession;
    busy = true;
    createError = "";
    let created: QuickNoteTag | null = null;
    let failure: unknown = null;
    try {
      created = await onCreate(value, newColor, newBackground);
    } catch (cause: unknown) {
      failure = cause;
    } finally {
      busy = false;
    }
    if (session !== pickerSession) return;
    if (created) {
      onSelect(created.id);
      closePicker();
      return;
    }
    createError = userErrorMessage(failure, t("quickNotes.tag.saveFailed"));
    // The input is disabled while saving, so it can take focus back only once busy clears.
    await tick();
    nameInput?.focus();
  }

  function chooseNewColor(next: EventColor): void {
    newColor = next;
    nameInput?.focus();
  }

  function chooseNewBackground(next: QuickNoteBackground | null): void {
    newBackground = next;
    nameInput?.focus();
  }

  function moveBetweenRows(event: KeyboardEvent): void {
    // The arrows belong to the name and the color of a new tag while there is one.
    if (creating || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const choices = rows();
    const next = menuFocusIndex(event.key, choices.findIndex((row) => row === document.activeElement), choices.length);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    focusFromKeyboard(choices[next]);
  }

  function handlePickerKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") {
      moveBetweenRows(event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (appearanceOpen) void toggleAppearance();
    else if (creating) cancelCreate();
    else closePicker();
  }

  const pickerStyle = $derived(position
    ? `left: ${position.left}px; top: ${position.top}px; max-height: ${position.maxHeight}px;`
    : "left: 0; top: 0;");
  const newColors = $derived(getQuickNoteColor(newColor, theme));
  const swatchWidthRem = swatchGridWidthRem(swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length), SWATCH_GRID_POINTER);

  // On phones the bottom sheet owns Back, Escape, and focus.
  $effect(() => {
    if (!open || mobileLayout) return;
    const deactivateFocus = picker
      ? activateModalFocus(picker, untrack(currentRow), returnToOrigin !== null)
      : () => undefined;
    // An error under the new tag's name changes the height, so a picker above its button stays against it.
    const observer = picker ? new ResizeObserver(place) : null;
    if (picker) observer?.observe(picker);
    window.addEventListener("keydown", handlePickerKeydown, true);
    return () => {
      deactivateFocus();
      observer?.disconnect();
      window.removeEventListener("keydown", handlePickerKeydown, true);
    };
  });
</script>

<button
  bind:this={button}
  type="button"
  class={buttonClass}
  aria-label={t("quickNotes.tag.assign")}
  title={shortcut ? t("common.withShortcut", t("quickNotes.tag.assign"), formatShortcut(shortcut)) : t("quickNotes.tag.assign")}
  aria-haspopup="dialog"
  aria-expanded={open}
  onclick={() => { if (open) closePicker(); else void openPicker(); }}
>
  <Tag class="size-4" strokeWidth={1.5} aria-hidden="true" />
</button>

{#snippet content()}
  <div bind:this={list} use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto overscroll-contain">
    <button
      type="button"
      class="menu-item"
      aria-pressed={tagId === null}
      onclick={() => choose(null)}
    >
      <span class="size-3 shrink-0 rounded-full border border-dashed border-muted-foreground" aria-hidden="true"></span>
      <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.none")}</span>
      {#if tagId === null}<Check class="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden="true" />{/if}
    </button>
    {#each tags as tag}
      <button
        type="button"
        class="menu-item"
        aria-pressed={tagId === tag.id}
        onclick={() => choose(tag.id)}
      >
        <span class="size-3 shrink-0 rounded-full border border-border" style="background-color: {getQuickNoteColor(tag.color, theme).bg};" aria-hidden="true"></span>
        <span class="min-w-0 flex-1 truncate">{tag.name}</span>
        {#if tagId === tag.id}<Check class="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden="true" />{/if}
      </button>
    {/each}
  </div>
  <div class="surface-floating-body flex shrink-0 flex-col border-t border-border">
    {#if creating}
      <form onsubmit={(event) => { event.preventDefault(); void submitCreate(); }}>
        <!-- The row keeps the height and dot position of the rows above, so naming a tag does not reshape the picker. -->
        <div class="flex min-h-(--panel-row-height) items-center gap-(--menu-item-gap) pl-2">
          <button
            bind:this={appearanceButton}
            type="button"
            class="-m-1 flex size-5 shrink-0 items-center justify-center rounded-full hover:bg-accent focus-visible:bg-accent focus-visible:outline-none aria-expanded:bg-accent"
            aria-label={t("quickNotes.tag.appearance")}
            title={t("quickNotes.tag.appearance")}
            aria-haspopup="dialog"
            aria-expanded={appearanceOpen}
            disabled={busy}
            onclick={() => void toggleAppearance()}
          >
            <span class="size-3 rounded-full border border-border" style="background-color: {newColors.bg};" aria-hidden="true"></span>
          </button>
          <input
            bind:this={nameInput}
            bind:value={name}
            type="text"
            maxlength={QUICK_NOTE_TAG_NAME_MAX_CHARS}
            class="field-bare min-w-0 flex-1"
            placeholder={t("quickNotes.tag.namePlaceholder")}
            aria-label={t("quickNotes.tag.namePlaceholder")}
            aria-invalid={createError ? "true" : undefined}
            disabled={busy}
            oninput={() => { createError = ""; }}
          />
          <button
            type="submit"
            class="flex size-7 shrink-0 items-center justify-center rounded-(--floating-item-radius) hover:bg-accent disabled:opacity-50"
            aria-label={t("quickNotes.tag.create")}
            title={t("quickNotes.tag.create")}
            disabled={busy || name.trim() === ""}
          >
            <Check class="size-4" strokeWidth={1.5} aria-hidden="true" />
          </button>
        </div>
        {#if createError}<p class="px-2 pt-0.5 text-panel-detail text-destructive" role="alert">{createError}</p>{/if}
      </form>
    {:else}
      <button bind:this={newTagButton} type="button" class="menu-item" onclick={() => void beginCreate()}>
        <span class="flex size-3 shrink-0 items-center justify-center" aria-hidden="true"><Plus class="size-3.5" strokeWidth={1.5} /></span>
        <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.new")}</span>
      </button>
    {/if}
  </div>
{/snippet}

{#if open && mobileLayout}
  <BottomSheet label={t("quickNotes.tag.assign")} onClose={closePicker}>
    <div class="flex min-h-0 flex-col">{@render content()}</div>
  </BottomSheet>
{:else if open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div use:portal class="fixed inset-0 z-90" aria-hidden="true" onclick={closePicker}></div>
  <div
    bind:this={picker}
    use:portal
    class="surface-floating fixed z-100 flex w-floating-sm flex-col overflow-hidden"
    style={pickerStyle}
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={t("quickNotes.tag.assign")}
  >
    {@render content()}
    {#if creating && appearanceOpen}
      <!-- Inside the picker so its Tab order covers both; a fixed panel is not clipped by the picker's overflow. -->
      <div
        bind:this={appearancePanel}
        class="surface-floating fixed max-h-[calc(100vh-1rem)] overflow-y-auto overscroll-contain p-2"
        style="left: {appearancePosition.left}px; top: {appearancePosition.top}px;"
        role="dialog"
        aria-label={t("quickNotes.tag.appearance")}
      >
        <p class="menu-label px-0.5 pt-0">{t("quickNotes.appearance.color")}</p>
        <ColorSwatchGrid
          selected={newColor}
          {theme}
          resolveColor={getQuickNoteColor}
          label={t("quickNotes.tag.color")}
          swatchLabel={(_entry, index) => `${t("quickNotes.tag.color")} ${index + 1}`}
          onSelect={chooseNewColor}
        />
        <p class="menu-label px-0.5 pt-3">{t("quickNotes.tag.background")}</p>
        <QuickNoteBackgroundGrid
          selected={newBackground}
          colors={newColors}
          widthRem={swatchWidthRem}
          onSelect={chooseNewBackground}
        />
      </div>
    {/if}
  </div>
{/if}

{#if createDialogOpen}
  <QuickNoteTagCreateDialog
    initialColor={pickQuickNoteTagColor(tags.map((tag) => tag.color), defaultColor)}
    {theme}
    {onCreate}
    onCreated={(tag) => choose(tag.id)}
    onClose={() => { createDialogOpen = false; }}
  />
{/if}
