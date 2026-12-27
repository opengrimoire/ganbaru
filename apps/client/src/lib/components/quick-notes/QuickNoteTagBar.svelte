<script lang="ts">
  import { tick } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import type { EventColor } from "$lib/calendar/types";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { quickNoteChipClass, quickNoteTagVisibleCount, quickNoteViewShortcut } from "$lib/quick-notes/tags";
  import { QUICK_NOTE_TAG_LIMIT, type QuickNoteBackground, type QuickNoteTag } from "$lib/quick-notes/types";
  import type { Theme } from "$lib/themes";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";
  import { createSortableDrag } from "$lib/utils/sortable-drag.svelte";
  import { touchHoldScrollGuard } from "$lib/utils/touch-hold";
  import QuickNoteTagChip from "./QuickNoteTagChip.svelte";
  import QuickNoteTagManager from "./QuickNoteTagManager.svelte";
  import QuickNoteTagMenu from "./QuickNoteTagMenu.svelte";

  type TagOverflowComponent = typeof import("./QuickNoteTagOverflow.svelte").default;

  /**
   * The Quick notes view row: All, then each tag in its color. On desktop the button that adds a tag follows the last one,
   * and tags that do not fit collapse into a button that lists every tag and adds new ones there; on phones the row shows
   * them all and scrolls sideways. Chips drag along the row to reorder.
   */
  let {
    tags,
    allSelected,
    selectedTagId,
    defaultColor,
    defaultBackground,
    theme,
    moving,
    onSelect,
    onRename,
    onColor,
    onBackground,
    onMove,
    onDelete,
    onDefaultColor,
    onDefaultBackground,
    onCreate,
    creating = $bindable(false),
    mobileLayout = false,
  }: {
    tags: readonly QuickNoteTag[];
    /** Whether All is the current view. */
    allSelected: boolean;
    /** The tag of the current view, or null when the view is not a tag. */
    selectedTagId: string | null;
    /** Color of new untagged notes, which All shows. */
    defaultColor: EventColor;
    /** Background of new untagged notes, or null for none. */
    defaultBackground: QuickNoteBackground | null;
    theme: Theme;
    /** Whether a tag move is still saving, which holds back the next one. */
    moving: boolean;
    onSelect: (tagId: string | null) => void;
    /** Rejects with a message to show when the name cannot be saved. */
    onRename: (tag: QuickNoteTag, name: string) => Promise<void>;
    onColor: (tag: QuickNoteTag, color: EventColor) => void;
    onBackground: (tag: QuickNoteTag, background: QuickNoteBackground | null) => void;
    /** Moves the tag to `targetIndex` in the full tag order. */
    onMove: (id: string, targetIndex: number) => void | Promise<void>;
    onDelete: (tag: QuickNoteTag) => void;
    onDefaultColor: (color: EventColor) => void;
    onDefaultBackground: (background: QuickNoteBackground | null) => void;
    /** Creates the tag, or rejects with an error whose message is shown. */
    onCreate: (name: string, color: EventColor, background: QuickNoteBackground | null) => Promise<QuickNoteTag>;
    /** Whether the name field for a new tag is showing at the end of the desktop row. */
    creating?: boolean;
    mobileLayout?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  let row = $state<HTMLDivElement | null>(null);
  let allChip = $state<HTMLButtonElement | null>(null);
  let measurer = $state<HTMLDivElement | null>(null);
  let moreButton = $state<HTMLButtonElement | null>(null);
  /** The measured widths the row is fitted from, or null before it has laid out. */
  let fit = $state.raw<{
    widths: readonly number[];
    available: number;
    gap: number;
    moreWidth: number;
    addWidth: number;
    nameWidth: number;
  } | null>(null);
  /**
   * How many leading tags fit beside All and the add button, or the overflow button when some do not fit. While a new tag
   * is being named, its field keeps its full width beside either.
   */
  const visibleCount = $derived.by(() => {
    if (!fit) return Number.POSITIVE_INFINITY;
    const available = creating ? fit.available - fit.nameWidth - fit.gap : fit.available;
    return quickNoteTagVisibleCount(fit.widths, available, fit.gap, fit.moreWidth, creating ? 0 : fit.addWidth);
  });
  let allMenuOpen = $state(false);
  let overflowOpen = $state(false);
  // The full tag list is needed only when tags overflow the row, so it stays out of the resident panel bundle.
  let TagOverflow = $state<TagOverflowComponent | null>(null);
  let overflowLoad: Promise<void> | null = null;

  const visibleTags = $derived(mobileLayout ? tags : tags.slice(0, visibleCount));
  const hiddenCount = $derived(tags.length - visibleTags.length);
  const selectedHidden = $derived(selectedTagId !== null && !visibleTags.some((tag) => tag.id === selectedTagId));
  const selectedTag = $derived(tags.find((tag) => tag.id === selectedTagId) ?? null);
  const allColors = $derived(getQuickNoteColor(defaultColor, theme));
  const moreColors = $derived(selectedHidden && selectedTag
    ? getQuickNoteColor(selectedTag.color, theme)
    : { bg: "var(--muted-foreground)", text: "var(--foreground)" });

  const drag = createSortableDrag({
    getIds: () => visibleTags.map((tag) => tag.id),
    canStart: () => !moving,
    commit: (id, targetIndex) => onMove(id, targetIndex),
    touchHold: true,
    axis: "x",
    scroller: () => (mobileLayout ? row : null),
  });

  function tagTitle(tag: QuickNoteTag, index: number): string {
    const shortcut = quickNoteViewShortcut(index + 1);
    return shortcut ? `${tag.name} (${t("calendar.toolbar.shortcutKey", shortcut)})` : tag.name;
  }

  function moreLabel(count: number): string {
    return formatNumber(localization.locale, count, { signDisplay: "always" });
  }

  function measure(): void {
    if (!row || !measurer) return;
    const gap = Number.parseFloat(getComputedStyle(row).columnGap) || 0;
    const widths = [...measurer.querySelectorAll<HTMLElement>("[data-measure-tag]")].map((element) => element.offsetWidth);
    const moreWidth = measurer.querySelector<HTMLElement>("[data-measure-more]")?.offsetWidth ?? 0;
    const addWidth = measurer.querySelector<HTMLElement>("[data-measure-add]")?.offsetWidth ?? 0;
    const nameWidth = measurer.querySelector<HTMLElement>("[data-measure-name]")?.offsetWidth ?? 0;
    const available = row.clientWidth - (allChip?.offsetWidth ?? 0) - gap;
    fit = { widths, available, gap, moreWidth, addWidth, nameWidth };
  }

  function closeAllMenu(restoreFocus: boolean): void {
    allMenuOpen = false;
    if (restoreFocus) void tick().then(() => allChip?.focus());
  }

  function loadOverflow(): Promise<void> {
    if (TagOverflow) return Promise.resolve();
    overflowLoad ??= import("./QuickNoteTagOverflow.svelte")
      .then((module) => { TagOverflow = module.default; })
      .finally(() => { overflowLoad = null; });
    return overflowLoad;
  }

  async function toggleOverflow(): Promise<void> {
    if (overflowOpen) {
      overflowOpen = false;
      return;
    }
    try {
      await loadOverflow();
    } catch (error: unknown) {
      console.warn("Quick notes tag list failed to load", error);
      return;
    }
    if (hiddenCount > 0) overflowOpen = true;
  }

  function closeOverflow(restoreFocus: boolean): void {
    overflowOpen = false;
    if (restoreFocus) void tick().then(() => moreButton?.focus());
  }

  $effect(() => {
    if (!row || !measurer) return;
    const observer = new ResizeObserver(measure);
    for (const element of [row, measurer, allChip]) if (element) observer.observe(element);
    return () => observer.disconnect();
  });

  $effect(() => {
    void tags;
    void tick().then(measure);
  });

  /** The view the row marks as selected: All, a tag, or none. */
  const selectedView = $derived(allSelected ? "all" : selectedTag?.id ?? null);
  let revealed = false;

  // On phones the selected chip scrolls into view with its neighbor peeking out, such as a tag that was just created.
  $effect(() => {
    if (!mobileLayout || selectedView === null) return;
    void tick().then(() => {
      const behavior = revealed && !prefersReducedMotion() ? "smooth" : "instant";
      revealed = true;
      row?.querySelector('[aria-pressed="true"]')?.scrollIntoView?.({ behavior, block: "nearest", inline: "nearest" });
    });
  });

  $effect(() => {
    if (hiddenCount === 0) overflowOpen = false;
  });

  $effect(() => () => drag.reset());
</script>

{#snippet chips()}
  <!-- Like a tag chip, a selected All opens its menu on click, here to choose the color new notes start with. -->
  <button
    bind:this={allChip}
    type="button"
    aria-pressed={allSelected}
    aria-haspopup={allSelected ? "menu" : undefined}
    aria-expanded={allSelected ? allMenuOpen : undefined}
    class={quickNoteChipClass(mobileLayout, allSelected)}
    style="--tag-bg: {allColors.bg}; --tag-fg: {allColors.text};"
    title={`${t("quickNotes.collection.active")} (${t("calendar.toolbar.shortcutKey", "1")})`}
    onclick={() => { if (allSelected) allMenuOpen = true; else onSelect(null); }}
    oncontextmenu={(event) => { event.preventDefault(); allMenuOpen = true; }}
  ><span class="truncate">{t("quickNotes.collection.active")}</span></button>
  {#each visibleTags as tag, index (tag.id)}
    <div
      class="flex shrink-0"
      {@attach drag.item(tag.id)}
    >
      <QuickNoteTagChip
        {tag}
        selected={selectedTagId === tag.id}
        title={tagTitle(tag, index)}
        {theme}
        {mobileLayout}
        move={{
          canMoveBack: !moving && index > 0,
          canMoveForward: !moving && index < tags.length - 1,
          onMove: (step) => void onMove(tag.id, index + step),
        }}
        onSelect={() => onSelect(tag.id)}
        onRename={(name) => onRename(tag, name)}
        onColor={(color) => onColor(tag, color)}
        onBackground={(background) => onBackground(tag, background)}
        onDelete={() => onDelete(tag)}
        onPointerDown={(event) => drag.pointerDown(event, tag.id)}
      />
    </div>
  {/each}
{/snippet}

{#if mobileLayout}
  <!-- The row reaches both screen edges, so a chip cut off at one shows that more lie beyond it. Its vertical padding leaves room for the shadow of a lifted chip. -->
  <div
    bind:this={row}
    class="hide-scrollbar -mx-3 -mt-1 -mb-2 scroll-px-10 overflow-x-auto overflow-y-hidden overscroll-x-contain pt-1 pb-2"
    role="group"
    aria-label={t("quickNotes.title")}
    {@attach touchHoldScrollGuard}
  >
    <div class="relative flex min-h-11 w-max items-center gap-1 px-3">
      {@render chips()}
    </div>
  </div>
{:else}
  <div
    bind:this={row}
    class="relative flex min-w-0 flex-1 items-center gap-1"
    role="group"
    aria-label={t("quickNotes.title")}
  >
    {@render chips()}
    {#if hiddenCount > 0}
      <button
        bind:this={moreButton}
        type="button"
        class="{quickNoteChipClass(mobileLayout, selectedHidden)} gap-1"
        style="--tag-bg: {moreColors.bg}; --tag-fg: {moreColors.text};"
        aria-label={t("quickNotes.tag.hiddenCount", hiddenCount)}
        title={t("quickNotes.tag.hiddenCount", hiddenCount)}
        aria-haspopup="dialog"
        aria-expanded={overflowOpen}
        onclick={() => void toggleOverflow()}
      >
        <span class="tabular-nums">{moreLabel(hiddenCount)}</span>
        <ChevronDown class="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden="true" />
      </button>
    {/if}
    {#if creating || hiddenCount === 0}
      <QuickNoteTagManager
        tagCount={tags.length}
        usedColors={tags.map((tag) => tag.color)}
        {defaultColor}
        {theme}
        {onCreate}
        bind:creating
        buttonClass="flex size-7 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent/60"
      />
    {/if}

    <!-- Chips measured at their natural width decide how many fit; the clip keeps the copies out of the layout. -->
    <div class="pointer-events-none invisible absolute inset-0 overflow-hidden" aria-hidden="true" inert>
      <div bind:this={measurer} class="flex w-max gap-1">
        {#each tags as tag (tag.id)}
          <span class={quickNoteChipClass(mobileLayout, false)} data-measure-tag><span class="truncate">{tag.name}</span></span>
        {/each}
        <span class="{quickNoteChipClass(mobileLayout, false)} gap-1" data-measure-more>
          <span class="tabular-nums">{moreLabel(tags.length)}</span>
          <ChevronDown class="size-3.5 shrink-0" strokeWidth={1.5} />
        </span>
        {#if tags.length < QUICK_NOTE_TAG_LIMIT}<span class="w-7 shrink-0" data-measure-add></span>{/if}
        <!-- As wide as the name field of a new tag can grow. -->
        <span class="w-32 shrink-0" data-measure-name></span>
      </div>
    </div>
  </div>
{/if}

{#if allMenuOpen}
  <QuickNoteTagMenu
    anchor={allChip}
    label={t("quickNotes.tag.defaultAppearance")}
    colorLabel={t("quickNotes.tag.defaultColor")}
    color={defaultColor}
    {theme}
    {mobileLayout}
    onColor={onDefaultColor}
    backgroundLabel={t("quickNotes.tag.defaultBackground")}
    background={defaultBackground}
    onBackground={onDefaultBackground}
    onClose={closeAllMenu}
  />
{/if}

{#if overflowOpen && TagOverflow}
  <TagOverflow
    anchor={moreButton}
    {tags}
    {selectedTagId}
    {defaultColor}
    {theme}
    canMove={!moving}
    {onCreate}
    onSelect={(tagId) => { closeOverflow(true); onSelect(tagId); }}
    {onRename}
    {onColor}
    {onBackground}
    {onMove}
    onDelete={(tag) => { closeOverflow(false); onDelete(tag); }}
    onClose={closeOverflow}
  />
{/if}
