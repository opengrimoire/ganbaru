<script lang="ts" module>
  import { WELCOME_MIN_CANVAS_W } from "$lib/vault/welcome-canvas";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";

  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  const MIN_CANVAS_W = BUILD_PLATFORM_PROFILE.shell === "mobile" ? WELCOME_MIN_CANVAS_W : 480;
  const MAX_CANVAS_W = 920;
  const MIN_CANVAS_H = 470;
  const MAX_CANVAS_H = 650;
  /** The bezel around the canvas, matching the other welcome scenes (`p-1.5`). */
  const BEZEL = 6;

  export const QUICK_NOTES_SCENE_MIN_WIDTH = MIN_CANVAS_W + 2 * BEZEL;
  export const QUICK_NOTES_SCENE_MAX_WIDTH = MAX_CANVAS_W + 2 * BEZEL;
  export const QUICK_NOTES_SCENE_MIN_HEIGHT = MIN_CANVAS_H + 2 * BEZEL;
  export const QUICK_NOTES_SCENE_MAX_HEIGHT = MAX_CANVAS_H + 2 * BEZEL;
</script>

<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Baseline from "@lucide/svelte/icons/baseline";
  import BellPlus from "@lucide/svelte/icons/bell-plus";
  import Brush from "@lucide/svelte/icons/brush";
  import Camera from "@lucide/svelte/icons/camera";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import CirclePlay from "@lucide/svelte/icons/circle-play";
  import ClosedCaption from "@lucide/svelte/icons/closed-caption";
  import Copy from "@lucide/svelte/icons/copy";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import FileVolume from "@lucide/svelte/icons/file-volume";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Mic from "@lucide/svelte/icons/mic";
  import Palette from "@lucide/svelte/icons/palette";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Plus from "@lucide/svelte/icons/plus";
  import Redo2 from "@lucide/svelte/icons/redo-2";
  import Search from "@lucide/svelte/icons/search";
  import Square from "@lucide/svelte/icons/square";
  import Tag from "@lucide/svelte/icons/tag";
  import TagPlus from "@lucide/svelte/icons/tag-plus";
  import Trash from "@lucide/svelte/icons/trash";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import QuickNoteBackgroundArt from "$lib/components/quick-notes/QuickNoteBackgroundArt.svelte";
  import { sheetSurfaceStyle, type SheetSurfaceColors } from "$lib/components/ui/sheet-surface";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import WelcomeCalendarDay from "$lib/components/vault/welcome/WelcomeCalendarDay.svelte";
  import WelcomeCursor from "$lib/components/vault/welcome/WelcomeCursor.svelte";
  import WelcomePhoneBottomBar, { WELCOME_PHONE_BOTTOM_BAR_H } from "$lib/components/vault/welcome/WelcomePhoneBottomBar.svelte";
  import WelcomeQuickNotesDrawing from "$lib/components/vault/welcome/WelcomeQuickNotesDrawing.svelte";
  import WelcomeQuickNotesRecorder from "$lib/components/vault/welcome/WelcomeQuickNotesRecorder.svelte";
  import WelcomeQuickNotesSketch from "$lib/components/vault/welcome/WelcomeQuickNotesSketch.svelte";
  import WelcomeTitleBar, { WELCOME_TITLE_BAR_PX, type WelcomeTitleTab } from "$lib/components/vault/welcome/WelcomeTitleBar.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { formatShortcut, NEW_QUICK_NOTE_SHORTCUT } from "$lib/keyboard-shortcuts";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { blendHex } from "$lib/color/math";
  import { formatPlaybackTime } from "$lib/music/playback";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import {
    QUICK_NOTE_CARD_IMAGE_ROWS,
    quickNoteCardImagePreview,
    quickNoteImageMosaic,
    type QuickNoteImageRowLayout,
  } from "$lib/quick-notes/image-layout";
  import { quickNoteTagVisibleCount } from "$lib/quick-notes/tags";
  import type { QuickNoteBackground } from "$lib/quick-notes/types";
  import {
    QUICK_NOTE_DESKTOP_MASONRY_DENSITY,
    QUICK_NOTE_MASONRY_GAP,
    quickNoteMasonryLayout,
    quickNoteMobileMasonryDensity,
    type MasonryPosition,
  } from "$lib/quick-notes/masonry";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import { pickFixedPopoverTop } from "$lib/utils/select-popover-position";
  import { welcomeCursorFrame, welcomeCursorHovered, type WelcomeCursorPoint } from "$lib/vault/welcome-cursor";
  import { WELCOME_NO_HOVER, welcomeHoverAt, welcomeHoverSame } from "$lib/vault/welcome-hover";
  import {
    QUICK_NOTES_CALENDAR_TARGET,
    QUICK_NOTES_CARD_ACTIONS,
    QUICK_NOTES_CAST,
    QUICK_NOTES_CLOSE_TARGET,
    QUICK_NOTES_CURSOR,
    QUICK_NOTES_EDITOR_TOOLS,
    QUICK_NOTES_FILTER_TAG,
    QUICK_NOTES_FILTER_TARGET,
    QUICK_NOTES_FILTERED_NOTES,
    QUICK_NOTES_IDEA_NOTE,
    QUICK_NOTES_IDEA_TAG,
    QUICK_NOTES_JOURNAL_NOTE,
    QUICK_NOTES_OTHER_NOTES,
    QUICK_NOTES_PHONE_BUTTON_TARGET,
    QUICK_NOTES_PHONE_CALENDAR_TARGET,
    QUICK_NOTES_PHONE_EDITOR_TOOLS,
    QUICK_NOTES_PINNED_NOTE,
    QUICK_NOTES_RECORDED_MS,
    QUICK_NOTES_REFERENCE_PHOTOS,
    QUICK_NOTES_TAG_ORDER,
    QUICK_NOTES_TITLE_BUTTON_TARGET,
    QUICK_NOTES_TOUCH,
    quickNotesDrawing,
    quickNotesEditor,
    quickNotesFiltered,
    quickNotesInserted,
    quickNotesJournalInserted,
    quickNotesOverlay,
    quickNotesPanelShown,
    quickNotesPinned,
    quickNotesRecorder,
    quickNotesSceneBeats,
    quickNotesSceneColors,
    quickNotesSceneTag,
    quickNotesSelection,
    type QuickNotesSceneCard,
    type QuickNotesSceneChecklistItem,
    type QuickNotesSceneTag,
  } from "$lib/vault/welcome-quick-notes-scene";

  /**
   * One frame of the welcome scene on Quick notes, drawn with the panel's own surfaces. It starts on the Calendar, whose
   * Quick notes button opens the panel over it, a centered modal with a pointer and, on a phone, a page from its bottom
   * bar. The notes carry the default tags Quotes and Journal and a References tag, whose note shows flower photos as a
   * card previews images, and the grocery list is pinned, from the Pin action of its card with a pointer and from the
   * selection bar a touch hold brings up on a phone. It moves under a Pinned heading as the rest glide under Others.
   * "Take a note" then opens the editor, where an idea is typed into its body, tagged Ideas from the editor's tag
   * picker, and given a sketch in the drawing editor, and once it closes the idea takes the first place among the
   * others. The tag bar's Journal then filters the notes down to the journal entries, and the composer and a new note
   * take the Journal tag's color and background, as a selected tag gives them. Today's entry is titled with the date,
   * given a voice recording from the recorder, and takes the first place among the journal entries. Tags that do not
   * fit the tag bar collapse into a count, as the tag bar does. The panel then closes back to the Calendar, by its
   * close button with a pointer and by the bottom bar's Calendar on a phone. Every style is a function of `elapsed`,
   * with no CSS transitions.
   */
  let { elapsed, width, height }: { elapsed: number; width: number; height: number } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const theme = getTheme();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";

  /** The title bar on desktop; a phone's Calendar section has no top bar. */
  const TOP_BAR_H = mobileShell ? 0 : WELCOME_TITLE_BAR_PX;
  /** The phone's bottom bar, which desktop does not draw. */
  const BOTTOM_BAR_H = mobileShell ? WELCOME_PHONE_BOTTOM_BAR_H : 0;
  /** The title bar's end padding, as the title bar draws it. */
  const TITLE_BAR_END_PX = 6;
  /** The title bar's tabs: the Calendar, which is showing. */
  const TITLE_TABS: readonly WelcomeTitleTab[] = [{ place: null, active: true }];
  /**
   * The desktop modal's largest size, and the room it leaves around itself besides the title bar's height. A phone's
   * panel is a page that fills the screen above its bottom bar.
   */
  const PANEL_MAX_W = 1000;
  const PANEL_MAX_H = 680;
  const PANEL_SIDE_GAP_PX = 16;
  const PANEL_BLOCK_GAP_PX = 12;
  /** The room a tag picker keeps from the canvas edges, as the picker places itself. */
  const PICKER_INSET_PX = 8;
  /** The room a phone's bottom sheet leaves above itself, as the bottom sheet does. */
  const SHEET_TOP_ROOM_PX = 40;
  /** A header button, as the panel draws them on each shell. */
  const HEADER_BUTTON_CLASS = mobileShell
    ? "flex min-h-12 min-w-12 shrink-0 items-center justify-center rounded-xl text-foreground"
    : "flex size-7 items-center justify-center rounded-md text-foreground";
  const HEADER_ICON_CLASS = mobileShell ? "size-5" : "size-3.5";
  /** A card's action button, as the card draws them. */
  const ACTION_CLASS = "flex size-7 items-center justify-center rounded-md";
  const ACTION_ACTIVE_CLASS = "bg-black/10 dark:bg-white/10";
  /** The icon and icon size of each card action besides Pin, which turns into Unpin. */
  const ACTION_ICONS = {
    color: { icon: Palette, size: "size-4" },
    tag: { icon: Tag, size: "size-4" },
    reminder: { icon: BellPlus, size: "size-4" },
    archive: { icon: Archive, size: "size-3.5" },
    trash: { icon: Trash, size: "size-3.5" },
    copy: { icon: Copy, size: "size-3.5" },
  } as const;
  /** A pinned and an other heading, as the panel draws them above their masonry. */
  const HEADING_CLASS = "px-1 text-[0.7rem] font-semibold uppercase tracking-[0.12em] text-muted-foreground";
  /** A phone's selection bar button, and how far the bar rises into place, as the panel draws and moves it. */
  const SELECTION_BUTTON_CLASS = "flex h-12 w-12 min-w-9 shrink items-center justify-center rounded-xl text-foreground";
  const SELECTION_BAR_RISE_PX = 12;
  /** A desktop editor toolbar button, as the editor draws them. */
  const EDITOR_BUTTON_CLASS = "flex size-8 shrink-0 items-center justify-center rounded-md";
  const EDITOR_ACTIVE_CLASS = "bg-current/10";
  /** The icon of each tool of the editor's toolbars, and the name of those the pointer or finger goes to. */
  const EDITOR_TOOL_ICONS = {
    add: Plus,
    formatting: Baseline,
    color: Palette,
    tag: Tag,
    reminder: BellPlus,
    images: ImagePlus,
    drawing: Brush,
    dictation: Mic,
    recording: FileVolume,
    checklist: ListChecks,
    archive: Archive,
    more: EllipsisVertical,
  } as const;
  const EDITOR_TOOL_CURSORS: Partial<Record<keyof typeof EDITOR_TOOL_ICONS, string>> = {
    add: "quick-notes-editor-add",
    tag: "quick-notes-editor-tag",
    drawing: "quick-notes-editor-draw",
    recording: "quick-notes-editor-record",
  };
  /** A recording's round buttons, as its player draws them on each shell. */
  const RECORDING_BUTTON_CLASS = cn("flex shrink-0 items-center justify-center rounded-full", mobileShell ? "size-11" : "size-8");
  /** The phone editor's buttons, as it draws them: tonal squares at the top, tonal circles in the bottom toolbar, and the plain back arrow. */
  const MOBILE_TONAL_BUTTON_CLASS = "flex size-11 shrink-0 items-center justify-center bg-current/10 *:size-5";
  const MOBILE_TOP_BUTTON_CLASS = `${MOBILE_TONAL_BUTTON_CLASS} rounded-2xl`;
  const MOBILE_TOOLBAR_BUTTON_CLASS = `${MOBILE_TONAL_BUTTON_CLASS} rounded-full`;
  const MOBILE_PLAIN_BUTTON_CLASS = "flex size-11 shrink-0 items-center justify-center rounded-full *:size-5";
  /** How far the desktop editor keeps from the canvas edges, and its largest size, as the editor sizes itself. */
  const EDITOR_INSET_PX = 8;
  const EDITOR_MAX_W = 540;
  const EDITOR_MAX_H = 560;
  /** The widest the sketch shows in the editor, so the body and the recording stay in view below it. */
  const EDITOR_SKETCH_MAX_W = "15rem";
  /** Today's date, from which a journal entry's title is counted back, in YYYY-MM-DD as a journal entry is named. */
  const TODAY = Temporal.Now.plainDateISO();
  /** The references note's photos, in the order of `QUICK_NOTES_REFERENCE_PHOTOS`, which gives their sizes. */
  const REFERENCE_PHOTO_URLS: readonly string[] = [
    new URL("../../../../../static/welcome/flowers/flower-1.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-2.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-3.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-4.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-5.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-6.webp", import.meta.url).href,
    new URL("../../../../../static/welcome/flowers/flower-7.webp", import.meta.url).href,
  ];
  /** The photos a card previews and how many it counts instead, laid out in rows as a card lays out its images. */
  const REFERENCE_PREVIEW = quickNoteCardImagePreview(QUICK_NOTES_REFERENCE_PHOTOS.map((size, index) => ({ ...size, url: REFERENCE_PHOTO_URLS[index] ?? "" })));
  const REFERENCE_ROWS = quickNoteImageMosaic(REFERENCE_PREVIEW.shown, QUICK_NOTE_CARD_IMAGE_ROWS);
  /** The photos' inset from the card edges and the gap between them, as a card's images have (px-3.5 and gap-1.5). */
  const PHOTO_INSET_PX = 14;
  const PHOTO_GAP_PX = 6;
  const BEATS = quickNotesSceneBeats(mobileShell);

  /** A note as a card draws it. */
  interface SceneCardView {
    key: string;
    tag: QuickNotesSceneTag | null;
    color: EventColor;
    background: QuickNoteBackground | null;
    title: string | null;
    body: string;
    checklist?: QuickNotesSceneCard["checklist"];
    drawing: boolean;
    photos: boolean;
    recordingMs: number | null;
  }

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);

  const sceneColors = $derived(quickNotesSceneColors(preferences.quickNotesDefaultColor));
  /** The scene's own notes, then the idea and today's journal entry as they show once written. */
  const castViews = $derived(QUICK_NOTES_CAST.map(castView));
  const ideaView = $derived<SceneCardView>({
    key: QUICK_NOTES_IDEA_NOTE,
    tag: QUICK_NOTES_IDEA_TAG,
    color: sceneColors.tags[QUICK_NOTES_IDEA_TAG],
    background: tagBackground(QUICK_NOTES_IDEA_TAG),
    title: null,
    body: t(`vaultSetup.quickNotes.notes.${QUICK_NOTES_IDEA_NOTE}`),
    drawing: true,
    photos: false,
    recordingMs: null,
  });
  const journalView = $derived<SceneCardView>({
    key: QUICK_NOTES_JOURNAL_NOTE,
    tag: QUICK_NOTES_FILTER_TAG,
    color: sceneColors.tags[QUICK_NOTES_FILTER_TAG],
    background: tagBackground(QUICK_NOTES_FILTER_TAG),
    title: TODAY.toString(),
    body: "",
    drawing: false,
    photos: false,
    recordingMs: QUICK_NOTES_RECORDED_MS,
  });

  const pinned = $derived(quickNotesPinned(elapsed, mobileShell));
  /** A phone's touch selection: the note a hold selected, and how far the selection bar has risen. */
  const selection = $derived(quickNotesSelection(elapsed, mobileShell));
  const editor = $derived(quickNotesEditor(elapsed, mobileShell, { ideaBody: ideaView.body, journalTitle: journalView.title ?? "" }));
  const overlay = $derived(quickNotesOverlay(elapsed, mobileShell));
  const drawing = $derived(quickNotesDrawing(elapsed, mobileShell));
  const recorder = $derived(quickNotesRecorder(elapsed, mobileShell));
  const inserted = $derived(quickNotesInserted(elapsed, mobileShell));
  /** How far the notes are filtered down to the journal entries, and how far today's entry has taken the first place among them. */
  const filtered = $derived(quickNotesFiltered(elapsed, mobileShell));
  const journalInserted = $derived(quickNotesJournalInserted(elapsed, mobileShell));
  /** Whether the panel shows over the Calendar. */
  const panelShown = $derived(quickNotesPanelShown(elapsed, mobileShell));
  const titleButtonHovered = $derived(!mobileShell && welcomeCursorHovered(QUICK_NOTES_CURSOR, elapsed) === QUICK_NOTES_TITLE_BUTTON_TARGET);
  /** Whether the groceries list has been pinned, which turns its Pin into Unpin. */
  const groceriesPinned = $derived(elapsed >= BEATS.pinTap);

  /** The tag of the note the editor writes: Ideas, picked for the idea, or Journal, which the filter gives today's entry. */
  const editorTag = $derived(editor?.note === QUICK_NOTES_JOURNAL_NOTE ? QUICK_NOTES_FILTER_TAG : QUICK_NOTES_IDEA_TAG);
  /** The editor's colors and background: the default ones a new note starts with, moving to its tag's as it takes the tag. */
  const editorColors = $derived(tintedColors(sceneColors.tags[editorTag], editor?.tagged ?? 0));
  const editorBackground = $derived(tintedBackground(editorTag, editor?.tagged ?? 0));
  /** The composer's colors and background: the default ones, moving to the Journal tag's as the filter selects it. */
  const composerColors = $derived(tintedColors(sceneColors.tags[QUICK_NOTES_FILTER_TAG], filtered));
  const composerBackground = $derived(tintedBackground(QUICK_NOTES_FILTER_TAG, filtered));
  /** Whether the tag bar has Journal selected rather than All. */
  const filterSelected = $derived(elapsed >= BEATS.filterTap);

  /** Whether the desktop pointer has left the canvas, where it hovers the named parts under it. A phone's touch hovers nothing. */
  const cursorAway = $derived(welcomeCursorFrame(QUICK_NOTES_CURSOR, elapsed).away);
  let cursorPoint = $state<WelcomeCursorPoint | null>(null);
  let hover = $state<readonly string[]>(WELCOME_NO_HOVER);

  let canvas = $state<HTMLDivElement>();
  let masonryWidth = $state(0);
  let measurer = $state<HTMLDivElement>();
  let pinnedHeadingSample = $state<HTMLDivElement>();
  let othersHeadingSample = $state<HTMLDivElement>();
  let picker = $state<HTMLDivElement>();
  let tagRow = $state<HTMLDivElement>();
  let allChip = $state<HTMLSpanElement>();
  let tagMeasurer = $state<HTMLDivElement>();
  /** How many tags fit in the tag bar beside All; the rest collapse into a count, as the tag bar does. */
  let visibleTagCount = $state(QUICK_NOTES_TAG_ORDER.length);

  /** A box in the logical pixels of the element it is measured against. */
  interface Box {
    top: number;
    left: number;
    width: number;
    height: number;
  }

  /** Bumped whenever the canvas or the measured notes resize or fonts finish loading, so the layout is measured again. */
  let layoutTick = $state(0);
  /** Each note's height at the masonry's card width, the idea and then today's journal entry last, and the heights of the Pinned and Others headings with their spacing. */
  let cardMeasure = $state<{ heights: readonly number[]; pinnedHeading: number; othersHeading: number } | null>(null);
  /** The editor's Tag button on the canvas while its picker is open, and the picker's size. */
  let pickerLayout = $state<{ anchor: Box; width: number; height: number } | null>(null);

  $effect(() => {
    const bump = () => {
      layoutTick += 1;
    };
    const observer = typeof ResizeObserver === "undefined" || !canvas ? null : new ResizeObserver(bump);
    if (canvas) observer?.observe(canvas);
    if (measurer) observer?.observe(measurer);
    const fonts = typeof document === "undefined" ? undefined : document.fonts;
    fonts?.addEventListener("loadingdone", bump);
    return () => {
      observer?.disconnect();
      fonts?.removeEventListener("loadingdone", bump);
    };
  });

  const density = $derived(mobileShell ? quickNoteMobileMasonryDensity(masonryWidth) : QUICK_NOTE_DESKTOP_MASONRY_DENSITY);
  /** The card width the masonry gives its columns, which the measured notes are laid out at. */
  const cardWidth = $derived(
    quickNoteMasonryLayout(masonryWidth, [0], density.minimumCardWidth, QUICK_NOTE_MASONRY_GAP, density.maximumColumns).positions[0]?.width ?? 0,
  );

  /**
   * The height of a row of the references note's photos at the card width: the row's width less its gaps, over the
   * summed shapes of its tiles, which gives every tile of the row that height at its share of the width.
   */
  function photoRowHeight(row: QuickNoteImageRowLayout): number {
    const width = (cardWidth - 2 * PHOTO_INSET_PX) * row.width - PHOTO_GAP_PX * (row.tiles.length - 1);
    const shapes = row.tiles.reduce((total, tile) => total + tile.aspect, 0);
    return shapes > 0 ? Math.max(0, width) / shapes : 0;
  }

  /** Measure the notes and the headings once they lay themselves out for the canvas and the language. */
  $effect(() => {
    void layoutTick;
    void cardWidth;
    void localization.locale;
    if (!measurer || !pinnedHeadingSample || !othersHeadingSample || cardWidth <= 0) return;
    const heights = Array.from(measurer.children, (element) => (element instanceof HTMLElement ? element.offsetHeight : 0));
    cardMeasure = { heights, pinnedHeading: pinnedHeadingSample.offsetHeight, othersHeading: othersHeadingSample.offsetHeight };
  });

  /**
   * Fit the leading tags beside All and the button that adds one, or the count of the rest when some do not fit, as the
   * tag bar does on desktop. A phone's row holds every tag and runs past the screen edge.
   */
  $effect(() => {
    void layoutTick;
    void canvasW;
    void localization.locale;
    if (mobileShell || !tagRow || !tagMeasurer) return;
    const gap = Number.parseFloat(getComputedStyle(tagRow).columnGap) || 0;
    const widths = Array.from(tagMeasurer.querySelectorAll<HTMLElement>("[data-measure-tag]"), (element) => element.offsetWidth);
    const moreWidth = tagMeasurer.querySelector<HTMLElement>("[data-measure-more]")?.offsetWidth ?? 0;
    const fixed = (allChip?.offsetWidth ?? 0) + gap;
    const addWidth = tagMeasurer.querySelector<HTMLElement>("[data-measure-add]")?.offsetWidth ?? 0;
    visibleTagCount = quickNoteTagVisibleCount(widths, tagRow.clientWidth - fixed, gap, moreWidth, addWidth);
  });

  const visibleTags = $derived(QUICK_NOTES_TAG_ORDER.slice(0, visibleTagCount));
  const hiddenTagCount = $derived(QUICK_NOTES_TAG_ORDER.length - visibleTags.length);

  /** The count of collapsed tags, signed as the tag bar shows it. */
  function moreLabel(count: number): string {
    return formatNumber(localization.locale, count, { signDisplay: "always" });
  }

  /** The background a note keeps once tagged `tag`: the tag's own, or the default one it started with when the tag has none. */
  function tagBackground(tag: QuickNotesSceneTag): QuickNoteBackground | null {
    return quickNotesSceneTag(tag).background ?? preferences.quickNotesDefaultBackground;
  }

  /** The default note colors `amount` of the way, from 0 to 1, to those of `color`. */
  function tintedColors(color: EventColor, amount: number): { bg: string; text: string } {
    const from = getQuickNoteColor(preferences.quickNotesDefaultColor, theme.current);
    if (amount <= 0) return from;
    const to = getQuickNoteColor(color, theme.current);
    return { bg: blendHex(to.bg, from.bg, Math.min(1, amount)), text: amount >= 0.5 ? to.text : from.text };
  }

  /** The default background, or `tag`'s once a note is past halfway to it. */
  function tintedBackground(tag: QuickNotesSceneTag, amount: number): QuickNoteBackground | null {
    return amount >= 0.5 ? tagBackground(tag) : preferences.quickNotesDefaultBackground;
  }

  /**
   * A scene note as its card draws it: a tagged note in its tag's color and background, an untagged one in the accent
   * color or in the default color and background new notes start with.
   */
  function castView(card: QuickNotesSceneCard): SceneCardView {
    const color = card.tag ? sceneColors.tags[card.tag] : card.accent ? sceneColors.accent : preferences.quickNotesDefaultColor;
    const background = card.background ?? (card.tag ? quickNotesSceneTag(card.tag).background : card.accent ? null : preferences.quickNotesDefaultBackground);
    const text = t(`vaultSetup.quickNotes.notes.${card.key}`);
    return {
      key: card.key,
      tag: card.tag,
      color,
      background,
      title: card.daysAgo !== undefined ? TODAY.subtract({ days: card.daysAgo }).toString() : card.titled ? text : null,
      body: card.titled ? "" : text,
      checklist: card.checklist,
      drawing: false,
      photos: card.photos === true,
      recordingMs: null,
    };
  }

  /** A place moved down by `top`. */
  function shifted(place: MasonryPosition, top: number): MasonryPosition {
    return { ...place, top: place.top + top };
  }

  /** A place `amount` of the way from `from` to `to`. */
  function mixPlace(from: MasonryPosition, to: MasonryPosition, amount: number): MasonryPosition {
    const mix = (a: number, b: number) => a + (b - a) * amount;
    return { left: mix(from.left, to.left), top: mix(from.top, to.top), width: mix(from.width, to.width) };
  }

  /**
   * The masonry of every note together; once the groceries list is pinned, its own masonry under the Pinned heading and
   * the others' under the Others heading, then with the idea first; and once filtered, the journal entries alone, then
   * with today's first.
   */
  const layouts = $derived.by(() => {
    if (!cardMeasure || masonryWidth <= 0) return null;
    const { heights, pinnedHeading, othersHeading } = cardMeasure;
    const lay = (list: readonly number[]) =>
      quickNoteMasonryLayout(masonryWidth, list, density.minimumCardWidth, QUICK_NOTE_MASONRY_GAP, density.maximumColumns);
    const heightOf = (key: string) => heights[QUICK_NOTES_CAST.findIndex((card) => card.key === key)] ?? 0;
    const pinnedLayout = lay([heightOf(QUICK_NOTES_PINNED_NOTE)]);
    const otherHeights = QUICK_NOTES_OTHER_NOTES.map(heightOf);
    const filteredHeights = QUICK_NOTES_FILTERED_NOTES.map(heightOf);
    const othersHeadingTop = pinnedHeading + pinnedLayout.height;
    return {
      all: lay(QUICK_NOTES_CAST.map((card) => heightOf(card.key))),
      pinned: pinnedLayout,
      others: lay(otherHeights),
      created: lay([heights[QUICK_NOTES_CAST.length] ?? 0, ...otherHeights]),
      filtered: lay(filteredHeights),
      journaled: lay([heights[QUICK_NOTES_CAST.length + 1] ?? 0, ...filteredHeights]),
      pinnedTop: pinnedHeading,
      othersHeadingTop,
      othersTop: othersHeadingTop + othersHeading,
    };
  });

  /**
   * Where each note is drawn and how far it shows: in its place among all the notes, carried under its heading as the
   * pin glides, along by one place among the others as the idea takes the first, and then, as the filter applies, a
   * journal entry glides to its place among the journal entries and every other note fades away. A journal entry moves
   * along by one place again as today's takes the first.
   */
  function cardPlace(key: string, index: number): (MasonryPosition & { opacity: number }) | null {
    if (!layouts) return null;
    const from = layouts.all.positions[index];
    if (!from) return null;
    const grouped = groupedPlace(key, from);
    const filteredIndex = QUICK_NOTES_FILTERED_NOTES.findIndex((note) => note === key);
    if (filteredIndex < 0) return { ...grouped, opacity: 1 - filtered };
    const kept = layouts.filtered.positions[filteredIndex];
    const place = kept && filtered > 0 ? mixPlace(grouped, kept, filtered) : grouped;
    const journaled = layouts.journaled.positions[filteredIndex + 1];
    return { ...(journaled && journalInserted > 0 ? mixPlace(place, journaled, journalInserted) : place), opacity: 1 };
  }

  /** A note's place from `from` among all the notes, carried under its heading as the pin glides and along as the idea takes the first place. */
  function groupedPlace(key: string, from: MasonryPosition): MasonryPosition {
    if (!layouts) return from;
    if (key === QUICK_NOTES_PINNED_NOTE) {
      const to = layouts.pinned.positions[0];
      return to ? mixPlace(from, shifted(to, layouts.pinnedTop), pinned) : from;
    }
    const otherIndex = QUICK_NOTES_OTHER_NOTES.findIndex((other) => other === key);
    const to = layouts.others.positions[otherIndex];
    if (!to) return from;
    const place = mixPlace(from, shifted(to, layouts.othersTop), pinned);
    const created = layouts.created.positions[otherIndex + 1];
    return created && inserted > 0 ? mixPlace(place, shifted(created, layouts.othersTop), inserted) : place;
  }

  const masonryHeight = $derived.by(() => {
    if (!layouts) return 0;
    const grouped = layouts.othersTop + layouts.others.height;
    const pinnedHeight = layouts.all.height + (grouped - layouts.all.height) * pinned;
    const created = pinnedHeight + (layouts.othersTop + layouts.created.height - pinnedHeight) * inserted;
    const kept = created + (layouts.filtered.height - created) * filtered;
    return kept + (layouts.journaled.height - kept) * journalInserted;
  });

  /** The idea's place once it shows: the first among the others, where it fades in, and fades away again as the filter leaves it out. */
  const ideaPlace = $derived.by(() => {
    const place = inserted > 0 && filtered < 1 ? layouts?.created.positions[0] : undefined;
    return place && layouts ? { ...shifted(place, layouts.othersTop), opacity: inserted * (1 - filtered) } : null;
  });

  /** Today's journal entry's place once it shows: the first among the journal entries, where it fades in. */
  const journalPlace = $derived.by(() => {
    const place = journalInserted > 0 ? layouts?.journaled.positions[0] : undefined;
    return place ? { ...place, opacity: journalInserted } : null;
  });

  /** Measure the desktop editor's tag picker against its Tag button while it is open. */
  $effect(() => {
    void layoutTick;
    void canvasW;
    void canvasH;
    void localization.locale;
    const anchor = !mobileShell && overlay === "tags" ? canvas?.querySelector<HTMLElement>('[data-cursor="quick-notes-editor-tag"]') : null;
    if (!canvas || !picker || !anchor) {
      pickerLayout = null;
      return;
    }
    pickerLayout = { anchor: relBox(anchor, canvas), width: picker.offsetWidth, height: picker.offsetHeight };
  });

  /** The open picker's place: above its button when it fits there, and below it otherwise. */
  const pickerPlace = $derived.by(() => {
    if (!pickerLayout) return null;
    const { anchor, width: pickerW, height: pickerH } = pickerLayout;
    const left = Math.min(Math.max(PICKER_INSET_PX, anchor.left), Math.max(PICKER_INSET_PX, canvasW - pickerW - PICKER_INSET_PX));
    return { left, top: pickFixedPopoverTop({ top: anchor.top, bottom: anchor.top + anchor.height }, pickerH, canvasH, "above") };
  });

  /** Follow the desktop pointer as it moves and as the notes change under it. */
  $effect(() => {
    void elapsed;
    void layoutTick;
    const next = mobileShell || cursorAway || !canvas ? WELCOME_NO_HOVER : welcomeHoverAt(canvas, canvasW, cursorPoint);
    if (!welcomeHoverSame(next, untrack(() => hover))) hover = next;
  });

  /** Whether the part named `name` is under the desktop pointer. */
  function hovered(name: string): boolean {
    return hover.includes(name);
  }

  /** A tag bar chip's colors: a faint tint, stronger under the pointer, or while selected the full color, a little darker under the pointer. */
  function chipStyle(color: EventColor, selected: boolean, chipHovered: boolean): string {
    const colors = getQuickNoteColor(color, theme.current);
    if (selected) return `background-color: ${colors.bg}; color: ${colors.text};${chipHovered ? " filter: brightness(0.95);" : ""}`;
    return `background-color: color-mix(in srgb, ${colors.bg} ${chipHovered ? 50 : 30}%, transparent); color: var(--foreground);`;
  }

  /** The collapsed tags' count chip, tinted with the muted foreground as the tag bar draws it while no hidden tag is selected. */
  function moreChipStyle(chipHovered: boolean): string {
    return `background-color: color-mix(in srgb, var(--muted-foreground) ${chipHovered ? 50 : 30}%, transparent); color: var(--foreground);`;
  }

  /** A tag bar chip, sized as the tag bar draws it on each shell. */
  const CHIP_CLASS = mobileShell
    ? "relative flex h-9 max-w-40 shrink-0 items-center rounded-lg px-3.5 text-sm"
    : "relative flex h-7 max-w-32 shrink-0 items-center rounded-md px-2.5 text-xs";

  function tagName(tag: QuickNotesSceneTag): string {
    return tag === "references" ? t("vaultSetup.quickNotes.referencesTag") : t(`quickNotes.defaultTags.${tag}`);
  }

  function checklistText(item: QuickNotesSceneChecklistItem): string {
    return t(`vaultSetup.quickNotes.checklist.${item}`);
  }

  /**
   * An element's place within `ancestor`, in the ancestor's logical pixels, so the scene's scale and any transform the two
   * share do not count.
   */
  function relBox(element: HTMLElement, ancestor: HTMLElement): Box {
    const rect = element.getBoundingClientRect();
    const origin = ancestor.getBoundingClientRect();
    const scale = ancestor.offsetWidth > 0 && origin.width > 0 ? origin.width / ancestor.offsetWidth : 1;
    return {
      top: (rect.top - origin.top) / scale,
      left: (rect.left - origin.left) / scale,
      width: rect.width / scale,
      height: rect.height / scale,
    };
  }
</script>

<!-- A card's tag badge, as the card draws it. -->
{#snippet badge(name: string)}
  <span class="inline-flex max-w-full truncate rounded-md bg-black/8 px-1.5 py-0.5 text-[0.65rem] font-medium dark:bg-white/10">{name}</span>
{/snippet}

<!-- An editor field's text as typed so far, or its dimmed placeholder while empty, with the caret when it shows. -->
{#snippet typedField(text: string, placeholder: string, placeholderClass: string, caret: boolean)}
  <!-- While empty, the caret sits over the placeholder's start, as a field draws it, so the placeholder holds still as it blinks. -->
  {#if text}{text}{#if caret}<WelcomeCaret />{/if}{:else}<span class="relative">{#if caret}<span class="absolute top-0 left-0"><WelcomeCaret /></span>{/if}<span class={placeholderClass}>{placeholder}</span></span>{/if}
{/snippet}

<!-- A note card, as the card draws it; `live` marks the drawn one rather than its measured copy. -->
{#snippet noteCard(card: SceneCardView, live: boolean)}
  {@const colors = getQuickNoteColor(card.color, theme.current)}
  {@const shown = live && !mobileShell && overlay === null && hovered(`card:${card.key}`)}
  {@const isPinned = card.key === QUICK_NOTES_PINNED_NOTE && groceriesPinned}
  {@const unchecked = card.checklist?.filter((entry) => !entry.checked) ?? []}
  {@const checked = (card.checklist?.length ?? 0) - unchecked.length}
  <!-- A phone's touch hold selects the note, which the masonry outlines. -->
  <div
    class={cn("relative isolate overflow-hidden rounded-xl", live && selection.note === card.key && "outline-2 outline-offset-2 outline-primary")}
    style:background-color={colors.bg}
    style:color={colors.text}
    data-scene-hover={live ? `card:${card.key}` : undefined}
    data-cursor={live && mobileShell ? `quick-notes-card-${card.key}` : undefined}
  >
    {#if card.background}<QuickNoteBackgroundArt design={card.background} {colors} />{/if}
    {#if card.photos}
      <!-- The photos keep the text's inset from the card edges, and the last tile counts the ones left out, as a card's images do. -->
      <span class="flex flex-col pt-3" style:padding-inline={`${PHOTO_INSET_PX}px`} style:gap={`${PHOTO_GAP_PX}px`}>
        {#each REFERENCE_ROWS as row, rowIndex (rowIndex)}
          <!-- Each row takes its height in pixels, so the card measures the same in its measured copy and on the canvas. -->
          <span class="mx-auto flex" style:width={`${row.width * 100}%`} style:height={`${photoRowHeight(row)}px`} style:gap={`${PHOTO_GAP_PX}px`}>
            {#each row.tiles as tile (tile.index)}
              <span class="relative min-w-0 overflow-hidden rounded-lg" style:flex={`${tile.share} ${tile.share} 0%`}>
                <img class="absolute inset-0 size-full object-cover" src={REFERENCE_PREVIEW.shown[tile.index]?.url} alt="" draggable="false" />
                {#if REFERENCE_PREVIEW.hidden > 0 && tile.index === REFERENCE_PREVIEW.shown.length - 1}
                  <span class="absolute inset-0 flex items-center justify-center bg-black/45 text-lg font-semibold text-white">{t("quickNotes.images.more", REFERENCE_PREVIEW.hidden)}</span>
                {/if}
              </span>
            {/each}
          </span>
        {/each}
      </span>
    {/if}
    {#if card.drawing}
      <span class="block px-3.5 pt-3"><WelcomeQuickNotesSketch class="rounded-lg" /></span>
    {/if}
    <span class={cn("block px-3.5 pt-3", mobileShell ? "pb-3" : "pb-2")}>
      {#if card.tag}
        <span class="-ml-1.5 mb-1.5 flex max-w-full flex-wrap items-center gap-1">{@render badge(tagName(card.tag))}</span>
      {/if}
      {#if card.title}<span class="mb-1.5 block wrap-break-word text-[0.92rem] font-semibold leading-snug">{card.title}</span>{/if}
      {#if card.body}<span class="line-clamp-12 text-[0.82rem] leading-relaxed whitespace-pre-line">{card.body}</span>{/if}
      {#if card.checklist}
        <!-- A checklist lists its unchecked items and counts the checked ones, as the card draws it. -->
        <span class="mt-1.5 block text-[0.82rem] leading-relaxed">
          {#each unchecked as entry (entry.item)}
            <span class="flex items-start gap-2">
              <Square class="mt-[0.3rem] size-3.5 shrink-0 opacity-60" strokeWidth={1.5} />
              <span class="min-w-0 wrap-break-word">{checklistText(entry.item)}</span>
            </span>
          {/each}
          {#if checked > 0}<span class="mt-0.5 block opacity-70">{t("quickNotes.checklist.moreChecked", checked)}</span>{/if}
        </span>
      {/if}
      {#if card.recordingMs !== null}
        <span class="mt-2 flex items-center gap-2 text-xs">
          <span class="flex min-w-0 flex-1 items-center gap-2 rounded-xl bg-current/10 px-2 py-1.5">
            <CirclePlay class="size-4 shrink-0" strokeWidth={1.5} />
            <span class="h-1 min-w-4 flex-1 rounded-full bg-current/25"></span>
            <span class="shrink-0 tabular-nums">{formatPlaybackTime(card.recordingMs)}</span>
          </span>
        </span>
      {/if}
    </span>
    {#if !mobileShell}
      <span class="flex min-h-9 items-center px-1.5 pb-1.5" style:opacity={live && !shown ? 0 : undefined}>
        {#each QUICK_NOTES_CARD_ACTIONS as action (action)}
          <!-- Copy copies the body and the checklist, so it is off in a note that has neither. -->
          {@const disabled = action === "copy" && !card.body && !card.checklist}
          <span
            data-cursor={live && action === "pin" ? `quick-notes-pin-${card.key}` : undefined}
            data-scene-hover={live && !disabled ? `${action}:${card.key}` : undefined}
            class={cn(ACTION_CLASS, disabled && "opacity-40", shown && hovered(`${action}:${card.key}`) && ACTION_ACTIVE_CLASS)}
          >
            {#if action !== "pin"}
              {@const { icon: ActionIcon, size } = ACTION_ICONS[action]}
              <ActionIcon class={size} strokeWidth={1.5} />
            {:else if live && isPinned}
              <PinOff class="size-3.5" strokeWidth={1.5} />
            {:else}
              <Pin class="size-3.5" strokeWidth={1.5} />
            {/if}
          </span>
        {/each}
      </span>
    {/if}
  </div>
{/snippet}

<!-- The selection circle a pointer finds on the card it points at, as the masonry draws it. -->
{#snippet selectionCircle(key: string)}
  {#if !mobileShell && overlay === null && hovered(`card:${key}`)}
    <span class="absolute -top-1.5 -left-1.5 z-10 flex size-6 items-center justify-center rounded-full bg-background text-foreground shadow-sm">
      <CircleDashed class="size-4" strokeWidth={1.75} />
    </span>
  {/if}
{/snippet}

<!-- A desktop editor button, filled under the pointer or while its picker is open, and dimmed while it is off, as the editor draws it. -->
{#snippet editorButton(name: string, Icon: typeof Pin, disabled = false, className = "", cursor: string | undefined = undefined, open = false)}
  <span
    data-cursor={cursor}
    data-scene-hover={`editor:${name}`}
    class={cn(EDITOR_BUTTON_CLASS, className, disabled && "opacity-35", (open || hovered(`editor:${name}`)) && EDITOR_ACTIVE_CLASS)}
  >
    <Icon class="size-4" strokeWidth={1.5} />
  </span>
{/snippet}

<!-- A tag picker's options and footer, as the picker draws them, with no tag checked as the new note has none yet. -->
{#snippet pickerContent()}
  <div class="surface-floating-body min-h-0 overflow-hidden">
    <span class={cn("menu-item", hovered("option:none") && "bg-accent")} data-scene-hover="option:none">
      <span class="size-3 shrink-0 rounded-full border border-dashed border-muted-foreground"></span>
      <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.none")}</span>
      <Check class="size-3.5 shrink-0" strokeWidth={1.5} />
    </span>
    {#each QUICK_NOTES_TAG_ORDER as tag (tag)}
      <span class={cn("menu-item", hovered(`option:${tag}`) && "bg-accent")} data-cursor={`quick-notes-option-${tag}`} data-scene-hover={`option:${tag}`}>
        <span class="size-3 shrink-0 rounded-full border border-border" style:background-color={getQuickNoteColor(sceneColors.tags[tag], theme.current).bg}></span>
        <span class="min-w-0 flex-1 truncate">{tagName(tag)}</span>
      </span>
    {/each}
  </div>
  <div class="surface-floating-body flex shrink-0 flex-col border-t border-border">
    <span class={cn("menu-item", hovered("new-tag") && "bg-accent")} data-scene-hover="new-tag">
      <span class="flex size-3 shrink-0 items-center justify-center"><Plus class="size-3.5" strokeWidth={1.5} /></span>
      <span class="min-w-0 flex-1 truncate">{t("quickNotes.tag.new")}</span>
    </span>
  </div>
{/snippet}

<!-- A phone's bottom sheet across the screen over a dimmed panel, as the bottom sheet draws itself, painted with the colors its opener gives it. -->
{#snippet phoneSheet(content: Snippet, surface: SheetSurfaceColors)}
  <div data-scene-cover class="absolute inset-0 z-40 flex flex-col justify-end" style:padding-top={`${SHEET_TOP_ROOM_PX}px`}>
    <div class="absolute inset-0 bg-(--sheet-backdrop) will-change-[opacity]"></div>
    <div class="welcome-sheet surface-floating relative z-10 flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none" style={sheetSurfaceStyle(surface)}>
      <div class="shrink-0 pt-3"></div>
      {@render content()}
    </div>
  </div>
{/snippet}

<!-- The add sheet of a phone editor's bottom toolbar, as it lists its options. -->
{#snippet addOptions()}
  <div class="surface-floating-body flex flex-col">
    <span class="menu-item"><Camera strokeWidth={1.5} /><span class="min-w-0 flex-1 truncate">{t("quickNotes.images.takePhoto")}</span></span>
    <span class="menu-item"><ImagePlus strokeWidth={1.5} /><span class="min-w-0 flex-1 truncate">{t("quickNotes.images.add")}</span></span>
    <span class="menu-item" data-cursor="quick-notes-add-drawing"><Brush strokeWidth={1.5} /><span class="min-w-0 flex-1 truncate">{t("quickNotes.drawing.add")}</span></span>
    <span class="menu-item" data-cursor="quick-notes-add-recording"><FileVolume strokeWidth={1.5} /><span class="min-w-0 flex-1 truncate">{t("quickNotes.recordings.add")}</span></span>
    <span class="menu-item"><ListChecks strokeWidth={1.5} /><span class="min-w-0 flex-1 truncate">{t("quickNotes.checklist.show")}</span></span>
  </div>
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5">
  <div
    bind:this={canvas}
    class="relative flex flex-col overflow-hidden rounded-2xl bg-background text-foreground"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
  >
    {#if !mobileShell}
      <!-- The title bar on the Calendar, with Quick notes open while the panel shows. -->
      <WelcomeTitleBar
        height={TOP_BAR_H}
        endPadding={TITLE_BAR_END_PX}
        tabs={TITLE_TABS}
        quickNotesOpen={panelShown}
        quickNotesHovered={titleButtonHovered}
        quickNotesCursor={QUICK_NOTES_TITLE_BUTTON_TARGET}
      />
    {/if}

    <!-- The Calendar the scene starts and ends on, under the panel. -->
    <div data-cursor={QUICK_NOTES_CALENDAR_TARGET} class="relative min-h-0 flex-1">
      <WelcomeCalendarDay />
    </div>

    {#if mobileShell}
      <!-- The phone's bottom bar, with Quick notes selected while its page shows and the Calendar otherwise. -->
      <WelcomePhoneBottomBar
        current={panelShown ? "quickNotes" : "calendar"}
        cursors={{ quickNotes: QUICK_NOTES_PHONE_BUTTON_TARGET, calendar: QUICK_NOTES_PHONE_CALENDAR_TARGET }}
      />
    {/if}

    <!--
      The Quick notes panel, open over the Calendar: a centered modal over the dimmed app, or on a phone a page above the
      bottom bar that shows at once, as the phone's pages do. It stays laid out while closed, so its notes are measured ahead.
      The panel covers the backdrop, which hides hover from everything outside itself, so the panel's own parts hover.
    -->
    {#if !mobileShell && panelShown}<div data-scene-cover class="surface-backdrop absolute inset-0"></div>{/if}
    <div
      data-scene-cover
      class={mobileShell ? "absolute inset-x-0 top-0 flex flex-col overflow-hidden text-foreground" : "surface-dialog absolute inset-0 m-auto flex flex-col overflow-hidden text-foreground"}
      style:width={mobileShell ? undefined : `${Math.min(PANEL_MAX_W, canvasW - PANEL_SIDE_GAP_PX)}px`}
      style:height={mobileShell ? undefined : `${Math.min(PANEL_MAX_H, canvasH - TOP_BAR_H - PANEL_BLOCK_GAP_PX)}px`}
      style:bottom={mobileShell ? `${BOTTOM_BAR_H}px` : undefined}
      style:background-color="var(--cal-bg)"
      style:visibility={panelShown ? undefined : "hidden"}
    >
      <div class={mobileShell ? "shrink-0 px-3 py-2" : "shrink-0 px-3 pt-3 pb-1.5"} style:padding-inline={!mobileShell && canvasW >= 640 ? "1rem" : undefined}>
        <!-- The tag bar: All, the tags, and on desktop the count of those that do not fit and the button that adds one. -->
        {#snippet tagBar()}
          <div
            bind:this={tagRow}
            class={mobileShell ? "relative -mr-3 flex min-h-11 min-w-0 items-center gap-1 overflow-hidden" : "relative flex min-w-0 flex-1 items-center gap-1"}
          >
            <span
              bind:this={allChip}
              class={CHIP_CLASS}
              style={chipStyle(preferences.quickNotesDefaultColor, !filterSelected, hovered("chip:all"))}
              data-scene-hover="chip:all"
            >
              <span class="truncate">{t("quickNotes.collection.active")}</span>
            </span>
            {#each visibleTags as tag (tag)}
              <!-- The filter's chip, which the pointer or finger selects, turning All off. -->
              <span
                class={CHIP_CLASS}
                style={chipStyle(sceneColors.tags[tag], tag === QUICK_NOTES_FILTER_TAG && filterSelected, hovered(`chip:${tag}`))}
                data-scene-hover={`chip:${tag}`}
                data-cursor={tag === QUICK_NOTES_FILTER_TAG ? QUICK_NOTES_FILTER_TARGET : undefined}
              >
                <span class="truncate">{tagName(tag)}</span>
              </span>
            {/each}
            {#if hiddenTagCount > 0}
              <!-- When the filter's chip does not fit, the pointer or finger finds it under the count. -->
              <span
                class={cn(CHIP_CLASS, "gap-1")}
                style={moreChipStyle(hovered("chip:more"))}
                data-scene-hover="chip:more"
                data-cursor={visibleTags.includes(QUICK_NOTES_FILTER_TAG) ? undefined : QUICK_NOTES_FILTER_TARGET}
              >
                <span class="tabular-nums">{moreLabel(hiddenTagCount)}</span>
                <ChevronDown class="size-3.5 shrink-0" strokeWidth={1.5} />
              </span>
            {/if}
            {#if !mobileShell}
              <span class={cn(HEADER_BUTTON_CLASS, "shrink-0", hovered("header:new-tag") && "bg-accent/60")} data-scene-hover="header:new-tag">
                <Plus class={HEADER_ICON_CLASS} strokeWidth={1.5} />
              </span>
            {/if}
            <!-- Chips measured at their natural width decide how many fit; the clip keeps the copies out of the layout. -->
            <div class="pointer-events-none invisible absolute inset-0 overflow-hidden" aria-hidden="true">
              <div bind:this={tagMeasurer} class="flex w-max gap-1">
                {#each QUICK_NOTES_TAG_ORDER as tag (tag)}
                  <span class={CHIP_CLASS} data-measure-tag><span class="truncate">{tagName(tag)}</span></span>
                {/each}
                <span class={cn(CHIP_CLASS, "gap-1")} data-measure-more>
                  <span class="tabular-nums">{moreLabel(QUICK_NOTES_TAG_ORDER.length)}</span>
                  <ChevronDown class="size-3.5 shrink-0" strokeWidth={1.5} />
                </span>
                <span class="w-7 shrink-0" data-measure-add></span>
              </div>
            </div>
          </div>
        {/snippet}
        <div class={mobileShell ? "flex min-w-0 flex-col gap-1" : "flex min-w-0 items-center gap-1"}>
          {#if !mobileShell}{@render tagBar()}{/if}
          <!-- Search, a new tag on a phone, Archive, and Trash, after the page's name above the tags on a phone, and before the close button on a desktop. -->
          <div class={mobileShell ? "-mr-2 flex min-h-12 min-w-0 items-center justify-end gap-1" : "ml-auto flex shrink-0 items-center gap-1"}>
            {#if mobileShell}<h2 class="min-w-0 flex-1 truncate px-1 font-semibold">{t("quickNotes.title")}</h2>{/if}
            {#each [{ name: "search", icon: Search }, ...(mobileShell ? [{ name: "new-tag", icon: TagPlus }] : []), { name: "archive", icon: Archive }, { name: "trash", icon: Trash }] as action (action.name)}
              <span class={cn(HEADER_BUTTON_CLASS, hovered(`header:${action.name}`) && "bg-accent/60")} data-scene-hover={`header:${action.name}`}>
                <action.icon class={HEADER_ICON_CLASS} strokeWidth={1.5} />
              </span>
            {/each}
            {#if !mobileShell}
              <span data-cursor={QUICK_NOTES_CLOSE_TARGET} class={cn(HEADER_BUTTON_CLASS, hovered("header:close") && "bg-accent/60")} data-scene-hover="header:close">
                <X class={HEADER_ICON_CLASS} strokeWidth={1.5} />
              </span>
            {/if}
          </div>
          {#if mobileShell}{@render tagBar()}{/if}
        </div>
      </div>

      <div class={mobileShell ? "relative min-h-0 flex-1 overflow-hidden px-3 pt-2 pb-4" : "relative min-h-0 flex-1 overflow-hidden px-3 pt-1.5 pb-3"} style:padding-inline={!mobileShell && canvasW >= 640 ? "1rem" : undefined}>
        <!-- The composer, in the color and background new notes start with: the default ones, or the selected tag's. -->
        {#if !mobileShell}
          <span
            data-cursor="quick-notes-composer"
            class="relative isolate mx-auto mb-4 flex min-h-12 w-2/3 items-center overflow-hidden rounded-xl px-4 text-left text-sm"
            style:background-color={composerColors.bg}
            style:color={composerColors.text}
          >
            {#if composerBackground}<QuickNoteBackgroundArt design={composerBackground} colors={composerColors} />{/if}
            {t("quickNotes.takeNoteWithShortcut", formatShortcut(NEW_QUICK_NOTE_SHORTCUT))}
          </span>
        {/if}

        <!-- The notes in their masonry, carried under the Pinned and Others headings as the pin glides. -->
        <div class="relative w-full" bind:clientWidth={masonryWidth} style:height={`${masonryHeight}px`}>
          {#if layouts && pinned > 0 && filtered < 1}
            {@const headings = pinned * (1 - filtered)}
            <!-- The headings show while a pinned note does, so they fade away as the filter leaves out the untagged pinned list. -->
            <div class="absolute inset-x-0 top-0" style:opacity={headings < 1 ? headings : undefined}>
              <h3 class={HEADING_CLASS}>{t("quickNotes.pinned")}</h3>
            </div>
            <div class="absolute inset-x-0 top-0 pt-5" style:transform={`translateY(${layouts.othersHeadingTop}px)`} style:opacity={headings < 1 ? headings : undefined}>
              <h3 class={HEADING_CLASS}>{t("quickNotes.others")}</h3>
            </div>
          {/if}
          {#each castViews as card, index (card.key)}
            {@const place = cardPlace(card.key, index)}
            {#if place && place.opacity > 0}
              <div
                class="absolute top-0 left-0"
                style:width={`${place.width}px`}
                style:transform={`translate(${place.left}px, ${place.top}px)`}
                style:opacity={place.opacity < 1 ? place.opacity : undefined}
              >
                {@render noteCard(card, true)}
                {@render selectionCircle(card.key)}
              </div>
            {/if}
          {/each}
          <!-- The new notes, each fading into the first place as the notes after it move along, the idea among the others and today's entry among the journal entries. -->
          {#each [{ view: ideaView, place: ideaPlace }, { view: journalView, place: journalPlace }] as created (created.view.key)}
            {#if created.place}
              <div
                class="absolute top-0 left-0"
                style:width={`${created.place.width}px`}
                style:transform={`translate(${created.place.left}px, ${created.place.top}px)`}
                style:opacity={created.place.opacity < 1 ? created.place.opacity : undefined}
              >
                {@render noteCard(created.view, true)}
                {@render selectionCircle(created.view.key)}
              </div>
            {/if}
          {/each}
        </div>

        <!-- The notes and the new ones laid out at their card width, and the headings with their spacing, measured for the masonry. -->
        <div class="pointer-events-none invisible absolute top-0 left-0 overflow-hidden" style:width={`${cardWidth}px`} aria-hidden="true">
          <div bind:this={measurer} class="flex flex-col">
            {#each [...castViews, ideaView, journalView] as card (card.key)}
              <div>{@render noteCard(card, false)}</div>
            {/each}
          </div>
          <div bind:this={pinnedHeadingSample} class="pb-2"><h3 class={HEADING_CLASS}>{t("quickNotes.pinned")}</h3></div>
          <div bind:this={othersHeadingSample} class="pt-5 pb-2"><h3 class={HEADING_CLASS}>{t("quickNotes.others")}</h3></div>
        </div>
      </div>

      {#if mobileShell && selection.bar < 1}
        <!-- The phone + button that creates a note, as Calendar's creates an event, fading out as the selection bar takes the bottom. -->
        <span
          data-cursor="quick-notes-composer"
          class="absolute bottom-4 right-4 z-20 flex min-h-14 min-w-14 items-center justify-center rounded-2xl bg-primary text-primary-foreground shadow-floating"
          style:opacity={selection.bar > 0 ? 1 - selection.bar : undefined}
        >
          <Plus size={25} strokeWidth={2} aria-hidden="true" />
        </span>
      {/if}

      {#if mobileShell && selection.bar > 0}
        <!-- The selection bar a touch hold brings up within thumb reach, with the one note selected, rising into place as the panel moves it. -->
        <div class="pointer-events-none absolute inset-x-3 bottom-3 z-10 grid items-end justify-items-center">
          <div
            class="surface-floating flex max-w-full items-center gap-0.5 overflow-hidden p-1"
            style:opacity={selection.bar < 1 ? selection.bar : undefined}
            style:transform={selection.bar < 1 ? `translateY(${(1 - selection.bar) * SELECTION_BAR_RISE_PX}px)` : undefined}
          >
            <span class="flex min-w-10 shrink-0 items-center justify-center px-2 text-base font-medium tabular-nums">{formatNumber(localization.locale, 1)}</span>
            <span class={SELECTION_BUTTON_CLASS}><ListChecks class="size-4" strokeWidth={1.5} /></span>
            <span data-cursor="quick-notes-selection-pin" class={SELECTION_BUTTON_CLASS}>
              {#if groceriesPinned}<PinOff class="size-4" strokeWidth={1.5} />{:else}<Pin class="size-4" strokeWidth={1.5} />{/if}
            </span>
            <span class={SELECTION_BUTTON_CLASS}><Palette class="size-4" strokeWidth={1.5} /></span>
            <span class={SELECTION_BUTTON_CLASS}><Tag class="size-4" strokeWidth={1.5} /></span>
            <span class={SELECTION_BUTTON_CLASS}><Archive class="size-4" strokeWidth={1.5} /></span>
            <span class={SELECTION_BUTTON_CLASS}><Trash class="size-4" strokeWidth={1.5} /></span>
            <span class={SELECTION_BUTTON_CLASS}><Copy class="size-4" strokeWidth={1.5} /></span>
          </div>
        </div>
      {/if}
    </div>

    {#if editor}
      <!-- The editor writing the new note, centered over a backdrop with a pointer and filling a phone's screen. -->
      <div
        data-scene-cover
        class={mobileShell ? "absolute inset-0 z-30 flex" : "surface-backdrop absolute inset-0 z-30 flex items-center justify-center"}
        style:opacity={editor.opacity < 1 ? editor.opacity : undefined}
      >
        <div
          class={mobileShell ? "relative isolate flex size-full flex-col overflow-hidden" : "surface-dialog relative isolate flex flex-col overflow-hidden"}
          style:width={mobileShell ? undefined : `${Math.min(EDITOR_MAX_W, canvasW - 2 * EDITOR_INSET_PX)}px`}
          style:height={mobileShell ? undefined : `${Math.min(EDITOR_MAX_H, canvasH - 2 * EDITOR_INSET_PX)}px`}
          style:background-color={editorColors.bg}
          style:color={editorColors.text}
        >
          {#if editorBackground}<QuickNoteBackgroundArt design={editorBackground} colors={editorColors} />{/if}
          {#if mobileShell}
            <!-- A phone closes the note with the back arrow at the top, beside the note's own actions. -->
            <div class="flex shrink-0 items-center gap-2 px-3 pt-2 pb-1">
              <span data-cursor="quick-notes-editor-close" class={MOBILE_PLAIN_BUTTON_CLASS}><ArrowLeft strokeWidth={1.5} /></span>
              <span class="ml-auto flex items-center gap-2">
                <span class={MOBILE_TOP_BUTTON_CLASS}><Pin strokeWidth={1.5} /></span>
                <span data-cursor="quick-notes-editor-tag" class={MOBILE_TOP_BUTTON_CLASS}><Tag strokeWidth={1.5} /></span>
                <span class={MOBILE_TOP_BUTTON_CLASS}><BellPlus strokeWidth={1.5} /></span>
                <span class={MOBILE_TOP_BUTTON_CLASS}><Archive strokeWidth={1.5} /></span>
              </span>
            </div>
          {/if}
          <div class={cn("flex min-h-0 flex-1 flex-col overflow-hidden", mobileShell ? "px-5 pt-2" : canvasW >= 640 ? "px-5 pt-5" : "px-4 pt-4")}>
            {#if editor.drawn}
              <!-- The sketch brought into the note, above its title as the editor shows images, with their remove button under the pointer. -->
              <div data-scene-hover="sketch" class={cn("relative w-full shrink-0", mobileShell ? "mb-2" : canvasW >= 640 ? "mb-5" : "mb-4")} style:max-width={EDITOR_SKETCH_MAX_W}>
                <WelcomeQuickNotesSketch class="rounded-lg" />
                {#if !mobileShell && hovered("sketch")}
                  <span class="absolute top-1.5 right-1.5 flex size-7 items-center justify-center rounded-full bg-black/55 text-white"><X class="size-4" strokeWidth={2} /></span>
                {/if}
              </div>
            {/if}
            <div class="flex items-center gap-2">
              <span class={cn("min-w-0 flex-1 truncate font-semibold", mobileShell ? "flex min-h-12 items-center text-xl" : "block text-lg")}>
                <span data-cursor="quick-notes-editor-title">
                  {@render typedField(editor.title, t("quickNotes.editor.titlePlaceholder"), "opacity-55", editor.titleCaret)}
                </span>
              </span>
              <!-- The pin centers on the title line without growing the row, its glyph on the right margin, as the editor places it. -->
              {#if !mobileShell}{@render editorButton("pin", Pin, false, "-my-2 -mr-2 -translate-y-0.75")}{/if}
            </div>
            <!-- A new note starts in its body, where the caret waits until the title is tapped. The body fills the note. -->
            <span class={cn("my-3 block shrink-0 grow rounded-md py-1 leading-relaxed", mobileShell ? "text-base" : "text-[0.92rem]")}>
              {@render typedField(editor.body, t("quickNotes.editor.bodyPlaceholder"), "opacity-50", editor.bodyCaret)}
            </span>
            {#if editor.recorded}
              <!-- The voice recording at the end of the note, with its transcript closed, as its player draws it. -->
              <div class={cn("mb-4 flex shrink-0 items-center rounded-2xl bg-current/10", mobileShell ? "gap-1 p-1" : "gap-1.5 px-1.5 py-1")}>
                <span class={cn(RECORDING_BUTTON_CLASS, hovered("recording:play") && EDITOR_ACTIVE_CLASS)} data-scene-hover="recording:play"><CirclePlay class="size-6" strokeWidth={1.5} /></span>
                <span class="h-1 min-w-0 flex-1 rounded-full bg-current/25"></span>
                <span class="w-10 shrink-0 text-right text-xs tabular-nums">{formatPlaybackTime(QUICK_NOTES_RECORDED_MS)}</span>
                <span class={cn(RECORDING_BUTTON_CLASS, hovered("recording:transcript") && EDITOR_ACTIVE_CLASS)} data-scene-hover="recording:transcript"><ClosedCaption class="size-5" strokeWidth={1.5} /></span>
                <span class={cn(RECORDING_BUTTON_CLASS, hovered("recording:remove") && EDITOR_ACTIVE_CLASS)} data-scene-hover="recording:remove"><Trash2 class="size-5" strokeWidth={1.5} /></span>
              </div>
            {/if}
            <!-- The empty space the editor keeps at the end of a note. -->
            <div class="h-8 shrink-0"></div>
          </div>
          {#if mobileShell}
            <!-- Text formatting is on while the body has the focus, Undo turns on once something is typed, and Redo stays off. -->
            <div class="@container shrink-0">
              <div class="flex items-center gap-1 px-3 pt-1 pb-2 @sm:gap-2">
                {#each QUICK_NOTES_PHONE_EDITOR_TOOLS as tool (tool)}
                  {@const ToolIcon = EDITOR_TOOL_ICONS[tool]}
                  <span data-cursor={EDITOR_TOOL_CURSORS[tool]} class={cn(MOBILE_TOOLBAR_BUTTON_CLASS, tool === "formatting" && !editor.bodyFocused && "*:opacity-35")}><ToolIcon strokeWidth={1.5} /></span>
                {/each}
                <span class="ml-auto flex items-center gap-1 @sm:gap-2">
                  <span class={cn(MOBILE_TOOLBAR_BUTTON_CLASS, !editor.body && !editor.title && "*:opacity-35")}><Undo2 strokeWidth={1.5} /></span>
                  <span class={cn(MOBILE_TOOLBAR_BUTTON_CLASS, "*:opacity-35")}><Redo2 strokeWidth={1.5} /></span>
                  <span class={MOBILE_TOOLBAR_BUTTON_CLASS}><EllipsisVertical strokeWidth={1.5} /></span>
                </span>
              </div>
            </div>
          {:else}
            <div class="flex min-h-12 shrink-0 flex-wrap items-center gap-0.5 border-t border-current/10 px-2.5 py-2" style:padding-inline={canvasW >= 640 ? "1rem" : undefined}>
              {#each QUICK_NOTES_EDITOR_TOOLS as tool (tool)}
                {@render editorButton(tool, EDITOR_TOOL_ICONS[tool], false, "", EDITOR_TOOL_CURSORS[tool], tool === "tag" && overlay === "tags")}
              {/each}
              <!-- Undo turns on once something is typed; nothing is undone, so Redo stays off. -->
              <span class="ml-auto flex items-center gap-0.5">
                {@render editorButton("undo", Undo2, !editor.body && !editor.title)}
                {@render editorButton("redo", Redo2, true)}
              </span>
              <span
                data-cursor="quick-notes-editor-close"
                data-scene-hover="editor:close"
                class={cn("ml-1 rounded-md px-3 py-1.5 text-sm font-medium", hovered("editor:close") && EDITOR_ACTIVE_CLASS)}
              >
                {t("quickNotes.editor.close")}
              </span>
            </div>
          {/if}
        </div>
      </div>
    {/if}

    {#if !mobileShell}
      <!-- The editor's tag picker. It stays laid out while hidden so its size is known. -->
      <div
        bind:this={picker}
        data-scene-cover
        class="surface-floating absolute z-40 flex w-floating-sm flex-col overflow-hidden"
        style:left={`${pickerPlace?.left ?? 0}px`}
        style:top={`${pickerPlace?.top ?? 0}px`}
        style:visibility={pickerPlace ? undefined : "hidden"}
      >
        {@render pickerContent()}
      </div>
    {:else if overlay === "tags"}
      <!-- The editor's tag picker, opened as a bottom sheet. -->
      {@render phoneSheet(pickerContent, { background: "var(--cal-bg)" })}
    {:else if overlay === "add"}
      <!-- The add sheet of the editor's bottom toolbar. -->
      {@render phoneSheet(addOptions, { background: editorColors.bg, foreground: editorColors.text })}
    {/if}

    {#if drawing}
      <WelcomeQuickNotesDrawing opacity={drawing.opacity} progress={drawing.progress} mobile={mobileShell} {hovered} />
    {/if}
    {#if recorder}
      <WelcomeQuickNotesRecorder opacity={recorder.opacity} recordedMs={recorder.recordedMs} level={recorder.level} mobile={mobileShell} {hovered} />
    {/if}

    <WelcomeCursor
      script={mobileShell ? QUICK_NOTES_TOUCH : QUICK_NOTES_CURSOR}
      {elapsed}
      width={canvasW}
      kind={mobileShell ? "touch" : "pointer"}
      bind:position={cursorPoint}
    />
  </div>
</div>

<style>
  /* A phone's bottom sheet spans the screen width, and its rows take the note text size, a full touch height, and the note text side margin, as the bottom sheet draws them. */
  .welcome-sheet { max-width:none; max-height:100%; border-inline:0; --panel-font-size:var(--paragraph-font-size); --panel-detail-font-size:calc(var(--paragraph-font-size) * 0.875); --panel-row-height:3rem; --menu-item-gap:0.875rem; font-size:var(--panel-font-size); }
  .welcome-sheet :global(.surface-floating-body) { padding-inline:0.75rem; }
  .welcome-sheet :global(.menu-item) { gap:var(--menu-item-gap); }
  .welcome-sheet :global(.menu-item > svg) { width:1.25rem; height:1.25rem; }
</style>
