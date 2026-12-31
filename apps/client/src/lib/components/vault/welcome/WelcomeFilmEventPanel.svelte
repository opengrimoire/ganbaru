<script lang="ts">
  import Ban from "@lucide/svelte/icons/ban";
  import Check from "@lucide/svelte/icons/check";
  import Bell from "@lucide/svelte/icons/bell";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Clock4 from "@lucide/svelte/icons/clock-4";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import Lock from "@lucide/svelte/icons/lock";
  import Monitor from "@lucide/svelte/icons/monitor";
  import Plus from "@lucide/svelte/icons/plus";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Search from "@lucide/svelte/icons/search";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import SquareDashedPlus from "@lucide/svelte/icons/square-dashed-plus";
  import Timer from "@lucide/svelte/icons/timer";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";
  import { untrack, type Component } from "svelte";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import StarredIconBadge from "$lib/components/ui/StarredIconBadge.svelte";
  import SheetGrabber from "$lib/components/ui/SheetGrabber.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { MUSIC_OUTPUT_DEVICES, UNSET_MUSIC_OUTPUT_DEVICE, musicOutputDeviceLabelKey } from "$lib/music/output-device";
  import { displayCanonicalTime } from "$lib/components/calendar/event-panel/date-time-controller.svelte";
  import { PANEL_MAX_WIDTH } from "$lib/components/calendar/event-panel/geometry-controller.svelte";
  import {
    EVENT_PANEL_SHEET_PEEK_PADDING_PX,
    EVENT_PANEL_SHEET_TOP_GAP,
  } from "$lib/components/calendar/event-panel/mobile-sheet-controller.svelte";
  import {
    clampFloatingLeft,
    clampFloatingTop,
    getAvailablePanelHeight,
    shouldConstrainPanelHeight,
  } from "$lib/components/calendar/event-panel/geometry";
  import { formatNotificationOffset } from "$lib/calendar/event-notifications";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import { formatDateLabel, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import type { PomodoroPresetKey } from "$lib/pomodoro/rhythm";
  import {
    projectPickerSubpanelGeometry,
    type ProjectPickerPanelBounds,
    type ProjectPickerPanelRect,
  } from "$lib/projects/picker-panels";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import {
    EVENT_PANEL_EDGE_MARGIN,
    getResponsivePanelWidth,
    pickEventPanelLayout,
    type EventPanelAnchor,
  } from "$lib/utils/responsive";
  import { pickSelectPopoverGeometry } from "$lib/utils/select-popover-position";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import MusicPlaylistIcon from "$lib/components/music/builder/MusicPlaylistIcon.svelte";
  import AudioLinesXIcon from "$lib/components/music/soundscape/AudioLinesXIcon.svelte";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import type {
    WelcomeEventPanelFrame,
    WelcomeEventPanelMusicPhase,
    WelcomeEventPanelPicker,
    WelcomeEventPanelPickerRow,
  } from "$lib/vault/welcome-event-panel";
  import { filmPressTransform } from "$lib/vault/welcome-film";
  import { WELCOME_PLACE_COLORS } from "$lib/vault/welcome-places";

  /**
   * The event panel of the welcome scenes, drawn with the event panel's own classes: it opens on an event, where a
   * project is picked from the project picker, which gives the event the project's name, color, Focus rhythm, and
   * music, a title may be typed over that name and the Music section opened with its rows' playlist pickers, and the
   * event is saved. On
   * desktop the panel floats over the Calendar as it would in a window the size of the canvas, with the picker's
   * dropdown and its projects flyout, except that where the Calendar would center it, the scene keeps it to the right
   * so the event stays in view; on a phone it is the bottom sheet, risen to its peek over the grid with Save in its
   * header, with the picker's full screen dialog, one list of every group and its projects.
   * Every frame is a function of `frame`, which the scene computes from its time.
   */
  let {
    frame,
    canvasWidth,
    canvasHeight,
    titleBarHeight,
    anchor,
    date,
    start,
    end,
    projectColor,
    title,
    picker,
    hovered = null,
  }: {
    frame: WelcomeEventPanelFrame;
    canvasWidth: number;
    canvasHeight: number;
    /** The height of the bar the panel keeps clear, as the window's title bar. */
    titleBarHeight: number;
    /** The drawn event's place on the canvas, as the Calendar anchors the panel on it. */
    anchor: EventPanelAnchor;
    date: Date;
    /** The event's start and end, in minutes since midnight. */
    start: number;
    end: number;
    /** The color the picked project gives the event. */
    projectColor: EventColor;
    /** The title typed into the panel. */
    title: string;
    /** The project picker's rows and the group and project picked; the Calendar film's when omitted. */
    picker?: WelcomeEventPanelPicker;
    /** The `data-cursor` name of the control the desktop pointer rests on, which shows as hovered. */
    hovered?: string | null;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const theme = getTheme();
  const preferences = getPreferences();
  const mobileLayout = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const notificationSchedulingAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "notifications.native-scheduling");
  const musicAssignmentsAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.context-assignments");

  const EDGE = EVENT_PANEL_EDGE_MARGIN;
  /** How much taller than its limit the panel may be before its body scrolls, as the panel allows. */
  const HEIGHT_TOLERANCE = 2;
  /** The project picker's measures, as the picker and its selector draw it. */
  const PICKER_MIN_WIDTH = 202;
  const PICKER_MAX_WIDTH = 259;
  const PICKER_RIGHT_NUDGE = 4;
  const PICKER_GAP = 4;
  const SUBPANEL_VISIBLE_ROWS = 6;
  const SUBPANEL_LIST_PADDING = 8;
  const SUBPANEL_ROW_HEIGHT = 32;
  const PICKER_AVATAR_SIZE = mobileLayout ? 18 : 16;
  const PICKER_GLYPH_SIZE = mobileLayout ? 18 : 13;
  const PICKER_ICON_STROKE_WIDTH = 1.6;
  /** The project trigger's icon, as the selector draws it. */
  const TRIGGER_ICON_SIZE = 18;
  const TRIGGER_EMPTY_STROKE_WIDTH = 1.6;
  const METADATA_ICON_SIZE = 11;
  const METADATA_ICON_CLASS = "shrink-0 translate-y-[0.5px]";
  const SECTION_ICON_SIZE = 14;
  /** The Music section's select triggers, as the event panel styles them. */
  const MUSIC_TRIGGER_CLASS = "relative flex h-7 w-full min-w-0 items-center gap-2 rounded border-0 bg-black/5 px-2.5 text-left text-[0.8rem] font-normal text-event-panel-input-text dark:bg-black/15";
  const MUSIC_ICON_SIZE = 14;
  const MUSIC_ICON_STROKE_WIDTH = 1.5;
  /** The playlist picker's measures, as the playlist select draws its popover. */
  const PLAYLIST_PICKER_WIDTH = FLOATING_WIDTH.lg;
  const PLAYLIST_PICKER_MAX_HEIGHT = 520;
  const showSounds = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.soundscapes");

  /** The Calendar film's picker: the project groups, and the University group's projects, where Thesis is picked. */
  const filmPicker = $derived<WelcomeEventPanelPicker>({
    groups: [
      { id: "university", color: WELCOME_PLACE_COLORS.university, label: t("vaultSetup.film.universityGroup") },
      { id: "health", color: WELCOME_PLACE_COLORS.health, label: t("vaultSetup.film.healthGroup") },
      { id: "personal", color: WELCOME_PLACE_COLORS.personal, label: t("vaultSetup.film.personalGroup") },
    ],
    projects: [
      { id: "thesis", color: WELCOME_PLACE_COLORS.thesis, label: t("vaultSetup.film.thesisProject") },
      { id: "assignments", color: WELCOME_PLACE_COLORS.assignments, label: t("vaultSetup.film.assignmentsProject") },
    ],
    group: "university",
    project: "thesis",
  });
  const shownPicker = $derived(picker ?? filmPicker);
  const pickerGroups = $derived(shownPicker.groups);
  const pickerProjects = $derived(shownPicker.projects);
  const pickedGroup = $derived(pickerGroups.find((row) => row.id === shownPicker.group) ?? pickerGroups[0]);
  const pickedProject = $derived(pickerProjects.find((row) => row.id === shownPicker.project) ?? pickerProjects[0]);

  interface FilmSection {
    key: string;
    icon: Component<{ size?: number }>;
    label: string;
    summary: string;
  }

  const pane = $derived(frame.pane);
  const picked = $derived(frame.picked);
  const typed = $derived(frame.typed);
  /** The name the picked project gives the event until one is typed over it: the project's own. */
  const defaultName = $derived(picked ? pickedProject.label : "");
  const typing = $derived(frame.typing);
  const caretOn = $derived(frame.caretOn);
  const pickTouch = $derived(frame.touches.projectPick);
  const saveTouch = $derived(frame.touches.save);
  const music = $derived(frame.music);

  const color = $derived(picked ? projectColor : undefined);
  const preset = $derived<PomodoroPresetKey>(frame.preset);
  const dateLabel = $derived(formatDateLabel(localization.locale, date, { weekday: "short", month: "short", day: "numeric" }));
  const startLabel = $derived(displayCanonicalTime(canonicalTime(start), preferences.calendarTimeFormat));
  const endLabel = $derived(displayCanonicalTime(canonicalTime(end), preferences.calendarTimeFormat));
  const sections = $derived.by<FilmSection[]>(() => [
    { key: "meeting", icon: Users, label: t("calendar.meeting.title"), summary: "" },
    { key: "pomodoro", icon: Timer, label: t("calendar.pomodoro.title"), summary: presetLabel(preset) },
    ...(notificationSchedulingAvailable
      ? [{ key: "notifications", icon: Bell, label: t("calendar.notifications.title"), summary: formatNotificationOffset(0, t) }]
      : []),
    { key: "repeat", icon: Repeat, label: t("calendar.recurrence.repeat"), summary: "" },
  ]);
  /** The Music section's summary: the phases whose rows play something. */
  const musicSummary = $derived.by(() => {
    if (!music?.enabled) return "";
    const plays = (phase: WelcomeEventPanelMusicPhase) => music.rows.some((row) => row.phase === phase && row.chosen);
    return t("calendar.eventPanel.musicPhases", plays("focus"), plays("short-break"), plays("long-break"));
  });
  /**
   * The Music section's body, drawn and measured while the section is closed, so it opens by its own height from the
   * first frame. Its shown height comes from the frame, not from a measure a frame behind, and so does the content's,
   * so the panel's size and scroll follow the opening section in the same frame.
   */
  let musicBodyHeight = $state(0);
  let musicShownHeight = $state(0);
  const musicOpenHeight = $derived(music ? musicBodyHeight * music.expanded : 0);

  /** The panel's parts, measured, so it sizes and places itself as the event panel does. */
  let barHeight = $state(0);
  let measuredContentHeight = $state(0);
  const contentHeight = $derived(measuredContentHeight - musicShownHeight + musicOpenHeight);
  let footerHeight = $state(0);
  const naturalHeight = $derived(barHeight + contentHeight + footerHeight);

  const panelWidth = $derived(getResponsivePanelWidth(canvasWidth, PANEL_MAX_WIDTH, EDGE));
  const layout = $derived(
    mobileLayout
      ? "fullscreen"
      : pickEventPanelLayout({
        viewport: { width: canvasWidth, height: canvasHeight },
        anchor,
        panelWidth: PANEL_MAX_WIDTH,
        edgeMargin: EDGE,
        titleBarHeight,
      }),
  );
  const minTop = $derived(titleBarHeight + EDGE);
  const availableHeight = $derived(getAvailablePanelHeight(canvasHeight, titleBarHeight, EDGE));
  const heightLimit = $derived(layout === "bottom" ? Math.min(560, availableHeight) : availableHeight);
  const constrained = $derived(mobileLayout || shouldConstrainPanelHeight(naturalHeight, heightLimit, HEIGHT_TOLERANCE));
  /** The phone sheet's root and the last row of its peek, measured to find the peek's height. */
  let sheetElement = $state<HTMLDivElement>();
  let peekEndElement = $state<HTMLDivElement>();
  let peekHeight = $state(0);
  $effect(() => {
    void canvasWidth;
    void canvasHeight;
    if (!mobileLayout || !layer || !sheetElement || !peekEndElement) return;
    // The sheet's transform moves both boxes alike, so their distance is the peek wherever the sheet is.
    const summaryBottom = canvasRect(layer, peekEndElement).bottom - canvasRect(layer, sheetElement).top;
    peekHeight = Math.round(summaryBottom + EVENT_PANEL_SHEET_PEEK_PADDING_PX);
  });
  const sheetVisible = $derived(peekHeight * frame.sheetRise);
  /** The body's scroll: the panel's visible height, so the scene can scroll its body to the end. */
  let viewportHeight = $state(0);
  const scrollOffset = $derived(constrained ? frame.scroll * Math.max(0, contentHeight - viewportHeight) : 0);

  const panelStyle = $derived.by(() => {
    if (mobileLayout) {
      return `left: 0; right: 0; bottom: 0; height: calc(100% - ${EVENT_PANEL_SHEET_TOP_GAP}); transform: translateY(calc((100% - ${sheetVisible}px) * ${1 - frame.sheetExpand}));`;
    }
    if (layout === "fullscreen") return `left: ${EDGE}px; right: ${EDGE}px; top: ${minTop}px; bottom: ${EDGE}px;`;
    const heightCss = constrained ? `height: ${Math.round(heightLimit)}px;` : "";
    if (layout === "bottom") {
      return `left: ${EDGE}px; right: ${EDGE}px; bottom: ${EDGE}px; max-height: ${Math.round(heightLimit)}px; ${heightCss}`;
    }
    const visibleHeight = Math.min(naturalHeight, availableHeight);
    const left = clampFloatingLeft(floatingLeft(), canvasWidth, panelWidth, EDGE);
    const top = clampFloatingTop(
      layout === "centered" ? Math.round((canvasHeight - visibleHeight) / 2) : anchor.y,
      canvasHeight,
      visibleHeight,
      minTop,
      EDGE,
    );
    return `left: ${Math.round(left)}px; top: ${Math.round(top)}px; width: ${Math.round(panelWidth)}px; max-height: ${Math.round(availableHeight)}px; ${heightCss}`;
  });

  /** Places on the canvas the desktop picker is laid out from, measured once the panel is drawn. */
  let layer = $state<HTMLDivElement>();
  let scrollElement = $state<HTMLDivElement>();
  let colorTrigger = $state<HTMLDivElement>();
  let pickerElement = $state<HTMLDivElement>();
  let groupRow = $state<HTMLDivElement>();
  let pickerHeight = $state(0);
  let flyoutFooterHeight = $state(0);
  /** The Music rows' playlist triggers, by phase, and the open playlist picker's natural height. */
  const musicTriggers = $state<Partial<Record<WelcomeEventPanelMusicPhase, HTMLDivElement>>>({});
  let playlistPickerHeight = $state(0);
  const playlistPicker = $derived(music?.picker ?? null);
  let measured = $state<{
    scroll: ProjectPickerPanelRect;
    colorTrigger: ProjectPickerPanelRect;
    picker: ProjectPickerPanelRect | null;
    groupRow: ProjectPickerPanelRect | null;
    musicTrigger: ProjectPickerPanelRect | null;
  } | null>(null);

  $effect(() => {
    void panelStyle;
    void pickerStyle;
    void pane;
    void scrollOffset;
    const musicTrigger = playlistPicker ? musicTriggers[playlistPicker.phase] : undefined;
    if (!layer || !scrollElement || !colorTrigger) {
      measured = null;
      return;
    }
    const next = {
      scroll: canvasRect(layer, scrollElement),
      colorTrigger: canvasRect(layer, colorTrigger),
      picker: pickerElement ? canvasRect(layer, pickerElement) : null,
      groupRow: groupRow ? canvasRect(layer, groupRow) : null,
      musicTrigger: musicTrigger ? canvasRect(layer, musicTrigger) : null,
    };
    // The picker is placed from these measures and measured again once placed, so only a real move is written back.
    if (!untrack(() => measured && sameMeasures(measured, next))) measured = next;
  });

  function sameMeasures(a: NonNullable<typeof measured>, b: NonNullable<typeof measured>): boolean {
    return sameRect(a.scroll, b.scroll)
      && sameRect(a.colorTrigger, b.colorTrigger)
      && sameRect(a.picker, b.picker)
      && sameRect(a.groupRow, b.groupRow)
      && sameRect(a.musicTrigger, b.musicTrigger);
  }

  function sameRect(a: ProjectPickerPanelRect | null, b: ProjectPickerPanelRect | null): boolean {
    if (!a || !b) return a === b;
    return a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height;
  }

  const canvasBounds = $derived<ProjectPickerPanelBounds>({
    left: EDGE,
    right: canvasWidth - EDGE,
    top: EDGE,
    bottom: canvasHeight - EDGE,
  });
  /** The picker's dropdown under the color trigger, right aligned to it and kept inside the panel's body. */
  const pickerStyle = $derived.by(() => {
    if (!measured || mobileLayout) return "visibility: hidden;";
    const anchorRect = measured.colorTrigger;
    const bounds = {
      left: Math.max(measured.scroll.left, canvasBounds.left),
      right: Math.min(measured.scroll.right, canvasBounds.right),
    };
    const width = Math.min(PICKER_MAX_WIDTH, Math.max(PICKER_MIN_WIDTH, Math.max(0, bounds.right - bounds.left)));
    const left = Math.min(Math.max(anchorRect.right + PICKER_RIGHT_NUDGE - width, bounds.left), bounds.right - width);
    const maxHeight = Math.max(0, canvasHeight - EDGE * 2);
    const height = Math.min(pickerHeight || maxHeight, maxHeight);
    const spaceBelow = canvasHeight - EDGE - anchorRect.bottom - PICKER_GAP;
    const spaceAbove = anchorRect.top - EDGE - PICKER_GAP;
    const openAbove = spaceBelow < height && spaceAbove > spaceBelow;
    const preferredTop = openAbove ? anchorRect.top - PICKER_GAP - height : anchorRect.bottom + PICKER_GAP;
    const top = Math.min(Math.max(EDGE, preferredTop), Math.max(EDGE, canvasHeight - EDGE - height));
    return `left: ${Math.round(left)}px; top: ${Math.round(top)}px; width: ${Math.round(width)}px; max-height: ${Math.round(maxHeight)}px;`;
  });
  /** The group's projects, in a flyout beside the group's row, placed by the picker's own geometry. */
  const flyoutStyle = $derived.by(() => {
    if (!measured?.picker || !measured.groupRow) return "visibility: hidden;";
    const { panel } = projectPickerSubpanelGeometry({
      anchorRect: measured.groupRow,
      panelRect: measured.picker,
      bounds: canvasBounds,
      gap: PICKER_GAP,
      footerHeight: flyoutFooterHeight,
      projectCount: pickerProjects.length,
      visibleRows: SUBPANEL_VISIBLE_ROWS,
      listPadding: SUBPANEL_LIST_PADDING,
      rowHeight: SUBPANEL_ROW_HEIGHT,
    });
    return `left: ${Math.round(panel.left)}px; top: ${Math.round(panel.top)}px; width: ${Math.round(panel.width)}px; height: ${Math.round(panel.height)}px; max-height: ${Math.round(panel.maxHeight)}px;`;
  });

  /** The playlist picker against its row's trigger, end aligned to it and kept on the canvas, as the select places it. */
  const playlistPickerStyle = $derived.by(() => {
    const triggerRect = measured?.musicTrigger;
    if (!triggerRect || playlistPickerHeight === 0) return "visibility: hidden;";
    const geometry = pickSelectPopoverGeometry({
      triggerRect,
      boundaryRect: { left: 0, top: 0, right: canvasWidth, bottom: canvasHeight, width: canvasWidth, height: canvasHeight },
      contentHeight: Math.min(playlistPickerHeight, PLAYLIST_PICKER_MAX_HEIGHT),
      contentWidth: PLAYLIST_PICKER_WIDTH,
      horizontalAlign: "end",
    });
    const width = geometry.width ?? PLAYLIST_PICKER_WIDTH;
    const maxHeight = Math.min(geometry.maxHeight, PLAYLIST_PICKER_MAX_HEIGHT);
    return `left: ${Math.round(geometry.left)}px; top: ${Math.round(geometry.top)}px; width: ${Math.round(width)}px; max-width: ${Math.round(geometry.maxWidth)}px; max-height: ${Math.round(maxHeight)}px;`;
  });

  /** Where the floating panel goes across, before it is kept inside the canvas, as the panel places itself. */
  /** The panel against the canvas's right edge, leaving the drawn event's left part and the Focus rail in view. */
  function rightAlignedLeft(): number {
    return canvasWidth - EDGE - panelWidth;
  }

  function floatingLeft(): number {
    if (layout === "centered") return rightAlignedLeft();
    const anchorLeft = anchor.x - anchor.width;
    const requiredSideSpace = panelWidth + EDGE * 2;
    if (anchorLeft >= requiredSideSpace) return anchorLeft - EDGE - panelWidth;
    if (canvasWidth - anchor.x >= requiredSideSpace) return anchor.x + EDGE;
    return rightAlignedLeft();
  }

  /**
   * An element's box on the canvas, in the canvas's own pixels, so the picker places itself the same way however the
   * film is scaled to fit its player.
   */
  function canvasRect(canvas: HTMLElement, element: HTMLElement): ProjectPickerPanelRect {
    const origin = canvas.getBoundingClientRect();
    const scale = canvas.offsetWidth > 0 ? origin.width / canvas.offsetWidth : 1;
    const rect = element.getBoundingClientRect();
    const left = (rect.left - origin.left) / scale;
    const top = (rect.top - origin.top) / scale;
    const width = rect.width / scale;
    const height = rect.height / scale;
    return { left, top, width, height, right: left + width, bottom: top + height };
  }

  function canonicalTime(minuteOfDay: number): string {
    return `${String(Math.floor(minuteOfDay / 60)).padStart(2, "0")}:${String(minuteOfDay % 60).padStart(2, "0")}`;
  }

  /** A preset's name, as the Pomodoro section sums it up. */
  function presetLabel(key: PomodoroPresetKey): string {
    switch (key) {
      case "adaptive": return t("calendar.pomodoro.adaptive");
      case "creative": return t("calendar.pomodoro.creative");
      case "balanced": return t("calendar.pomodoro.balanced");
      case "deep": return t("calendar.pomodoro.deepFocus");
      case "extended": return t("calendar.pomodoro.extended");
    }
  }

  /** A phase's name, as the Music section labels its rows. */
  function phaseLabel(phase: WelcomeEventPanelMusicPhase): string {
    return t(`music.assignment.phase.${phase}`);
  }

  /** The floating panel is placed from its measured height, so it stays hidden until its first measure. */
  const placed = $derived(mobileLayout ? peekHeight > 0 : naturalHeight > 0);
  const pickerOpen = $derived(pane !== null);
  /** The desktop picker's group row stays highlighted while its projects are open; the project row while it is pressed. */
  const groupHighlighted = $derived(pane === "projects" || hovered === "panel-group");
  const projectHighlighted = $derived(pickTouch > 0 || hovered === "panel-project-pick");
</script>


{#snippet searchField()}
  <div class={cn("field flex items-center gap-1.5", mobileLayout ? "min-h-12 rounded-xl pl-3" : "py-0 pl-2 pr-1")}>
    <Search size={PICKER_GLYPH_SIZE} strokeWidth={PICKER_ICON_STROKE_WIDTH} class="shrink-0 text-popover-foreground/60" />
    <span
      class={cn(
        "project-picker-search field-bare truncate text-popover-foreground/60",
        mobileLayout && "flex h-12 items-center text-base",
      )}
    >{t("calendar.eventPanel.searchProjects")}</span>
  </div>
{/snippet}

{#snippet groupRowContent(group: WelcomeEventPanelPickerRow)}
  <ProjectAvatar place={{ name: group.label, color: group.color }} size={PICKER_AVATAR_SIZE} class="shrink-0" />
  <span class="truncate">{group.label}</span>
  <span class="flex items-center justify-end self-stretch">
    <ChevronRight size={PICKER_GLYPH_SIZE} strokeWidth={PICKER_ICON_STROKE_WIDTH} class="size-4 text-popover-foreground/60" />
  </span>
{/snippet}

{#snippet footerButton(label: string)}
  <div class={cn("flex min-w-0 flex-1 items-center justify-center gap-1.5 px-1 text-popover-foreground", mobileLayout ? "min-h-12 rounded-xl text-base" : "min-h-8 rounded-floating-item")}>
    <Plus size={PICKER_GLYPH_SIZE} strokeWidth={PICKER_ICON_STROKE_WIDTH} class="shrink-0" />
    <span class="truncate">{label}</span>
  </div>
{/snippet}

<!-- The footer of the groups: a new group or a new project outside every group. -->
{#snippet groupsFooter()}
  <div class={cn("relative z-10 shrink-0 bg-popover", mobileLayout ? "p-2" : "p-1.5")}>
    <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
    <div class={cn("flex items-center", mobileLayout ? "min-h-12" : "min-h-8")}>
      {@render footerButton(t("calendar.eventPanel.newGroup"))}
      <div class="mx-1 h-5 border-l border-border/70"></div>
      {@render footerButton(t("calendar.eventPanel.newProject"))}
    </div>
  </div>
{/snippet}

{#snippet projectRow(project: WelcomeEventPanelPickerRow)}
  <div
    data-cursor={project.id === pickedProject.id ? "panel-project-pick" : undefined}
    class={cn("menu-item relative flex gap-2 text-popover-foreground", mobileLayout && "min-h-12 px-3 pl-9.5 text-base")}
    data-highlighted={project.id === pickedProject.id && projectHighlighted ? "" : undefined}
  >
    <StarredIconBadge>
      <ProjectAvatar place={{ name: project.label, color: project.color }} size={PICKER_AVATAR_SIZE} />
    </StarredIconBadge>
    <span class="min-w-0 flex-1 truncate">{project.label}</span>
  </div>
{/snippet}

<div bind:this={layer} class="pointer-events-none absolute inset-0 z-49" style:visibility={placed ? undefined : "hidden"} aria-hidden="true">
  <div
    bind:this={sheetElement}
    class={cn("panel-root absolute flex flex-col", mobileLayout && "rounded-t-sheet")}
    data-mobile={mobileLayout || undefined}
    style="box-shadow: 0 0 2px 0px var(--panel-edge), 0 1px 2px var(--panel-shadow); background-color: var(--panel-bg); {panelStyle}"
  >
    {#if mobileLayout}
      <!-- The sheet's header: the grabber, then close and Save. -->
      <div bind:offsetHeight={barHeight} class="sticky top-0 z-10 shrink-0" style="background-color: var(--panel-bg);">
        <div class="relative">
          <SheetGrabber surface="var(--panel-bg)" />
          <span data-cursor="panel-grabber" class="absolute inset-y-0 left-1/2 w-9 -translate-x-1/2"></span>
        </div>
        <div class="flex items-center gap-1 px-1">
          <div class="panel-chrome flex h-12 w-12 shrink-0 items-center justify-center rounded-floating-item text-muted-foreground">
            <X size={22} />
          </div>
          <div class="flex-1"></div>
          <div class="flex h-12 shrink-0 items-center pl-1 pr-3">
            <span
              data-cursor="panel-save"
              class="relative flex h-(--sheet-pill-height) items-center rounded-full bg-foreground px-6 text-[0.866667rem] font-medium text-background"
              style:transform={filmPressTransform(saveTouch)}
            >
              {t("common.save")}
            </span>
          </div>
        </div>
      </div>
    {:else}
      <!-- The drag bar. -->
      <div bind:offsetHeight={barHeight} class="sticky top-0 z-10 flex items-center pl-4 pr-2" style="background-color: var(--sidebar);">
        <div class="flex flex-1 items-center justify-center py-2.5">
          <div class="h-[1.5px] w-9 bg-muted-foreground/50"></div>
        </div>
      </div>
    {/if}

    <div class={cn("relative min-h-0", constrained ? "flex-1 overflow-hidden" : "shrink-0")}>
      <div
        bind:this={scrollElement}
        bind:clientHeight={viewportHeight}
        class={cn("event-panel-scroll hide-scrollbar overscroll-contain", constrained ? "h-full overflow-hidden" : "overflow-visible")}
      >
        <div bind:offsetHeight={measuredContentHeight} style:transform={scrollOffset > 0 ? `translateY(${-scrollOffset}px)` : undefined}>
          <!-- The title, the project and color triggers, and the date and time. -->
          <div class={cn("shrink-0 px-4", !mobileLayout && "pt-2.5")}>
            <div class="relative top-0.5 flex items-center gap-2.5 px-1">
              <div data-cursor="panel-title" class="title-wrapper relative min-w-0 flex-1" data-focused={typing || undefined}>
                <div
                  class={cn(
                    "w-full overflow-hidden whitespace-pre bg-transparent py-0.5 text-[1rem] font-semibold",
                    typed || defaultName ? "text-foreground" : "text-event-panel-placeholder",
                  )}
                >{#if typed}{typed}{:else if defaultName}<span class={cn(typing && "bg-(--selection-background)")}>{defaultName}</span>{:else if !typing}{t("calendar.eventPanel.titlePlaceholder")}{/if}{#if typing && caretOn && (typed || !defaultName)}<WelcomeCaret />{/if}{#if typing && !typed && !defaultName && !caretOn}&#8203;{/if}</div>
              </div>
              <div class={cn("event-identity-controls flex items-center", mobileLayout ? "gap-1" : "gap-2.5")}>
                <div
                  data-control
                  data-cursor="panel-project"
                  class={cn(
                    "event-identity-trigger relative flex shrink-0 items-center justify-center text-event-panel-muted-text",
                    mobileLayout ? "min-h-12 min-w-12 rounded-xl" : "size-4.5 rounded-sm",
                  )}
                >
                  {#if picked}
                    <ProjectAvatar place={{ name: pickedProject.label, color: pickedProject.color }} size={TRIGGER_ICON_SIZE} />
                  {:else}
                    <SquareDashedPlus size={TRIGGER_ICON_SIZE} strokeWidth={TRIGGER_EMPTY_STROKE_WIDTH} />
                  {/if}
                </div>
                <div
                  bind:this={colorTrigger}
                  data-control
                  class={cn(
                    "event-identity-trigger",
                    mobileLayout ? "flex size-12 shrink-0 items-center justify-center rounded-xl" : "size-4.5 shrink-0 rounded-sm",
                  )}
                  style:background-color={mobileLayout ? undefined : getEventColor(color, theme.current).bg}
                >
                  {#if mobileLayout}
                    <span class="size-5 rounded-md border border-border" style:background-color={getEventColor(color, theme.current).bg}></span>
                  {/if}
                </div>
              </div>
            </div>
            <hr class="border-event-panel-divider mx-1 mt-0.5" />

            <div class="mt-1.5 flex flex-col gap-px px-1">
              <div
                bind:this={peekEndElement}
                class="date-time-grid relative text-[0.866667rem] leading-none"
                data-stacked={panelWidth < 300 || undefined}
              >
                <div class="relative z-1 min-w-0 justify-self-start">
                  <div data-control class="date-chip max-w-full rounded py-0.5 text-event-panel-input-text">{dateLabel}</div>
                </div>
                <div class="time-group relative z-2 flex items-center justify-center gap-1.5 py-0.5">
                  <span
                    class={cn(
                      "time-input-shell relative z-30 rounded text-center text-event-panel-input-text",
                      preferences.calendarTimeFormat === "12h" ? "text-[0.8rem]" : "text-[0.866667rem]",
                    )}
                    data-value={startLabel}
                  ><span class="time-input flex items-center justify-center bg-transparent px-0 py-0.5">{startLabel}</span></span>
                  <span class="text-muted-foreground/60">-</span>
                  <span
                    class={cn(
                      "time-input-shell relative z-30 rounded text-center text-event-panel-input-text",
                      preferences.calendarTimeFormat === "12h" ? "text-[0.8rem]" : "text-[0.866667rem]",
                    )}
                    data-value={endLabel}
                  ><span class="time-input flex items-center justify-center bg-transparent px-0 py-0.5">{endLabel}</span></span>
                </div>
                <div class="relative z-1 min-w-0 justify-self-end text-right">
                  <div data-control class="date-chip max-w-full rounded py-0.5 text-event-panel-input-text">{dateLabel}</div>
                </div>
              </div>
            </div>
          </div>

          <!-- Timed, busy, and private. -->
          <div class="flex flex-col gap-3 px-4 pb-0 pt-1.5">
            <div class="flex w-full items-center justify-evenly overflow-hidden rounded-none bg-event-panel-contrast text-[0.733333rem]">
              <div data-control class="flex min-w-0 max-w-full items-center justify-center gap-1.5 rounded-none px-0 py-1.5 text-foreground">
                <Clock4 size={METADATA_ICON_SIZE} class={METADATA_ICON_CLASS} />
                <span class="translate-y-[1.13px] truncate">{t("calendar.eventPanel.timed")}</span>
              </div>
              <div data-control class="flex min-w-0 max-w-full items-center justify-center gap-1.5 rounded-none px-0 py-1.5 text-foreground">
                <Ban size={METADATA_ICON_SIZE} class={METADATA_ICON_CLASS} />
                <span class="translate-y-[1.13px] truncate">{t("calendar.eventPanel.busy")}</span>
              </div>
              <div data-control class="flex min-w-0 max-w-full items-center justify-center gap-1.5 rounded-none px-0 py-1.5 capitalize text-foreground">
                <Lock size={METADATA_ICON_SIZE} class={METADATA_ICON_CLASS} />
                <span class="translate-y-[1.13px] truncate">{t("calendar.eventPanel.visibilityPrivate")}</span>
              </div>
            </div>
          </div>

          <!-- The sections, with Pomodoro and notifications on as on a new event. -->
          <div class="flex shrink-0 flex-col gap-1.5 px-4 py-1.5">
            {#each sections as section (section.key)}
              {@const enabled = section.summary !== ""}
              <div class="flex flex-col overflow-hidden rounded-none" style="background-color: var(--panel-contrast);">
                <div class="section-header flex items-stretch">
                  <div
                    data-control
                    class={cn(
                      "section-toggle flex w-10 shrink-0 items-center justify-center",
                      enabled ? "bg-black/3 text-foreground dark:bg-black/30" : "text-muted-foreground/50",
                    )}
                  >
                    <section.icon size={SECTION_ICON_SIZE} />
                  </div>
                  <div data-control class="flex flex-1 items-center gap-2.5 px-3 py-2 text-left">
                    <span class={cn("translate-y-[1.13px] text-[0.8rem]", enabled ? "text-foreground" : "text-muted-foreground")}>{section.label}</span>
                    <span class="ml-auto translate-y-[1.13px] truncate text-[0.733333rem] text-muted-foreground">{section.summary}</span>
                  </div>
                </div>
              </div>
            {/each}
            {#if musicAssignmentsAvailable}
              {@const musicOn = music?.enabled ?? false}
              <!-- The Music section, which opens on a playlist row for each phase. -->
              <div class="flex flex-col overflow-hidden rounded-none" style="background-color: var(--panel-contrast);">
                <div class="section-header flex items-stretch">
                  <div
                    data-control
                    class={cn(
                      "section-toggle flex w-10 shrink-0 items-center justify-center",
                      musicOn ? "bg-black/3 text-foreground dark:bg-black/30" : "text-muted-foreground/50",
                    )}
                  >
                    <Music size={SECTION_ICON_SIZE} />
                  </div>
                  <div data-control data-cursor="panel-music" class="relative flex min-w-0 flex-1 items-center gap-2.5 px-3 py-2 text-left">
                    <span class={cn("translate-y-[1.13px] text-[0.8rem]", musicOn ? "text-foreground" : "text-muted-foreground")}>{t("calendar.eventPanel.music")}</span>
                    <span class="ml-auto min-w-0 translate-y-[1.13px] truncate text-[0.733333rem] text-muted-foreground">{musicSummary}</span>
                  </div>
                </div>
                <div bind:offsetHeight={musicShownHeight} class="overflow-hidden" style:height={`${musicOpenHeight}px`} inert={musicOpenHeight === 0 || undefined}>
                  {#if music}
                    <div bind:offsetHeight={musicBodyHeight} class="music-body py-2.5 pl-1" style="background-color: var(--panel-bg);">
                      <div class={cn("music-grid", showSounds && "phase-columns")}>
                        <span class="col-span-full truncate text-[0.8rem] text-foreground">{t("calendar.eventPanel.musicPlaysOn")}</span>
                        <div class="col-span-full grid grid-cols-2 gap-2">
                          {#each MUSIC_OUTPUT_DEVICES as device (device)}
                            {@const DeviceIcon = device === "mobile" ? Smartphone : Monitor}
                            <div
                              data-control
                              class={cn(
                                "flex h-(--control-height) min-w-0 items-center gap-2 rounded px-2.5 text-left text-[0.8rem]",
                                device === UNSET_MUSIC_OUTPUT_DEVICE
                                  ? "bg-black/5 text-event-panel-input-text dark:bg-black/15"
                                  : "bg-black/2.5 text-muted-foreground dark:bg-black/7.5",
                              )}
                            >
                              <DeviceIcon size={MUSIC_ICON_SIZE} strokeWidth={MUSIC_ICON_STROKE_WIDTH} class="shrink-0 text-muted-foreground" />
                              <span class="min-w-0 flex-1 truncate">{t(musicOutputDeviceLabelKey(device))}</span>
                            </div>
                          {/each}
                        </div>
                        {#each music.rows as row (row.phase)}
                          <span class="music-label truncate text-[0.8rem] text-foreground">{phaseLabel(row.phase)}</span>
                          <div bind:this={musicTriggers[row.phase]} data-control data-cursor={`panel-playlist-${row.phase}`} class={MUSIC_TRIGGER_CLASS}>
                            {#if !row.chosen}
                              <span class="flex min-w-0 flex-1 items-center gap-2">
                                <VolumeX size={MUSIC_ICON_SIZE} strokeWidth={MUSIC_ICON_STROKE_WIDTH} class="shrink-0 text-muted-foreground" />
                                <span class="min-w-0 flex-1 truncate">{t("common.none")}</span>
                              </span>
                            {:else}
                              <span class="flex min-w-0 flex-1 items-center gap-2">
                                <span class="grid size-3.5 shrink-0 place-items-center text-muted-foreground">
                                  <MusicPlaylistIcon icon={row.playlistIcon} size={MUSIC_ICON_SIZE} strokeWidth={MUSIC_ICON_STROKE_WIDTH} />
                                </span>
                                <span class="min-w-0 flex-1 truncate">{row.playlistName}</span>
                              </span>
                            {/if}
                            <ChevronDown
                              size={13}
                              strokeWidth={2}
                              class={cn("shrink-0 text-muted-foreground", playlistPicker?.phase === row.phase && "rotate-180")}
                            />
                          </div>
                          {#if showSounds}
                            <div data-control class={MUSIC_TRIGGER_CLASS}>
                              <AudioLinesXIcon size={MUSIC_ICON_SIZE} strokeWidth={MUSIC_ICON_STROKE_WIDTH} class="shrink-0 text-muted-foreground" />
                              <span class="min-w-0 flex-1 truncate">{t("common.none")}</span>
                              <ChevronDown size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />
                            </div>
                          {/if}
                        {/each}
                      </div>
                    </div>
                  {/if}
                </div>
              </div>
            {/if}
          </div>
        </div>
      </div>
    </div>

    {#if !mobileLayout}
      <!-- Save, outside the scrolling body. -->
      <div
        bind:offsetHeight={footerHeight}
        class={cn("shrink-0 px-4", layout === "fullscreen" ? "pb-2 pt-1" : "pb-3.5 pt-1.5")}
        style="background-color: var(--panel-bg);"
      >
        <div class="panel-footer-actions flex">
          <div
            data-control
            data-cursor="panel-save"
            class="relative flex flex-1 items-center justify-center gap-2 bg-foreground/90 py-1.5 text-[0.866667rem] text-background"
          >
            <span>{t("calendar.eventPanel.saveShortcut", formatShortcut("Mod + Enter"))}</span>
          </div>
        </div>
      </div>
    {/if}
  </div>

  {#if pickerOpen && mobileLayout}
    <!-- The picker's full screen dialog: one list of the groups, each with its projects under it. -->
    <div class="absolute inset-0 z-80 box-border flex items-stretch justify-center p-2">
      <div class="surface-backdrop absolute inset-0"></div>
      <div class="relative z-10 h-full min-h-0 w-full max-w-xl">
        <div class="project-picker-panel surface-floating flex h-full min-h-0 w-full flex-col overflow-hidden rounded-2xl">
          <div class="border-b border-border/70 p-2">
            <div class="flex min-h-14 items-center gap-1">
              <h2 class="min-w-0 flex-1 truncate px-2 text-base font-semibold">{t("projects.navigator.pickerLabel")}</h2>
              <div class="flex min-h-12 min-w-12 items-center justify-center rounded-xl">
                <X size={22} strokeWidth={PICKER_ICON_STROKE_WIDTH} />
              </div>
            </div>
            {@render searchField()}
          </div>
          <div class="relative min-h-0 flex-1">
            <div class="hide-scrollbar h-full min-h-0 overflow-hidden overscroll-contain px-1 py-2">
              <div class="grid px-1">
                {#each pickerGroups as group (group.id)}
                  <div class="px-1">
                    <div class="flex items-center">
                      <div class="menu-item relative min-h-12 min-w-0 flex-1 gap-2 px-3 text-base">
                        <ProjectAvatar place={{ name: group.label, color: group.color }} size={PICKER_AVATAR_SIZE} class="shrink-0" />
                        <span class="min-w-0 flex-1 truncate">{group.label}</span>
                      </div>
                      <span class="flex size-12 shrink-0 items-center justify-center rounded-xl text-popover-foreground/60">
                        <Plus size={PICKER_GLYPH_SIZE} strokeWidth={PICKER_ICON_STROKE_WIDTH} />
                      </span>
                    </div>
                    {#if group.id === pickedGroup.id}
                      <div class="grid">
                        {#each pickerProjects as project (project.id)}
                          {@render projectRow(project)}
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            </div>
          </div>
          {@render groupsFooter()}
        </div>
      </div>
    </div>
  {:else if pickerOpen}
    <!-- The picker's dropdown under the color trigger, with the tapped group's projects in a flyout beside it. -->
    <div class="absolute z-61" style={pickerStyle}>
      <div
        bind:this={pickerElement}
        bind:offsetHeight={pickerHeight}
        class="project-picker-panel surface-floating flex min-h-0 w-full flex-col overflow-hidden"
      >
        <div class="px-1.5 pb-0.5 pt-1.5">{@render searchField()}</div>
        <div class="relative min-h-0 flex-1">
          <div class="hide-scrollbar h-full min-h-0 overflow-hidden pb-1 pt-0.5">
            <div class="grid pl-1">
              {#each pickerGroups as group (group.id)}
                <div class="pl-1 pr-1">
                  {#if group.id === pickedGroup.id}
                    <div
                      bind:this={groupRow}
                      data-cursor="panel-group"
                      class="menu-item relative grid grid-cols-[1rem_minmax(0,1fr)_1rem] gap-2"
                      data-highlighted={groupHighlighted ? "" : undefined}
                    >
                      {@render groupRowContent(group)}
                    </div>
                  {:else}
                    <div class="menu-item grid grid-cols-[1rem_minmax(0,1fr)_1rem] gap-2">
                      {@render groupRowContent(group)}
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          </div>
        </div>
        {@render groupsFooter()}
      </div>
    </div>
    {#if pane === "projects"}
      <div class="project-picker-panel surface-floating absolute z-61 flex min-h-0 flex-col overflow-hidden" style={flyoutStyle}>
        <div class="relative min-h-0 flex-1">
          <div class="hide-scrollbar h-full min-h-0 overflow-hidden px-1 py-1">
            <div class="grid">
              {#each pickerProjects as project (project.id)}
                {@render projectRow(project)}
              {/each}
            </div>
          </div>
        </div>
        <div bind:offsetHeight={flyoutFooterHeight} class="relative z-10 shrink-0 bg-popover p-1.5">
          <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
          <div class="menu-item justify-center">
            <Plus size={PICKER_GLYPH_SIZE} strokeWidth={PICKER_ICON_STROKE_WIDTH} class="shrink-0" />
            <span class="truncate">{t("calendar.eventPanel.newProject")}</span>
          </div>
        </div>
      </div>
    {/if}
  {/if}

  {#if playlistPicker}
    <!-- The phase's playlist picker: none, then every playlist with its count, the row's playlist or none checked. -->
    <div class="surface-floating absolute z-80 flex min-h-0 flex-col overflow-hidden" style={playlistPickerStyle}>
      <div bind:offsetHeight={playlistPickerHeight} class="flex flex-col">
        <div class="shrink-0 px-1.5 pt-1.5">
          <div class="field flex items-center gap-1.5">
            <Search size={13} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
            <span class="field-bare truncate text-muted-foreground">{t("music.assignment.searchPlaylists")}</span>
          </div>
        </div>
        <div class="surface-floating-body">
          <div class="menu-item">
            <VolumeX size={15} strokeWidth={1.75} />
            <span class="min-w-0 flex-1 truncate font-medium">{t("common.none")}</span>
            {#if playlistPicker.selected === null}<Check size={14} />{/if}
          </div>
          {#each playlistPicker.options as option (option.key)}
            {@const chosen = option.key === playlistPicker.selected}
            {@const targeted = option.key === playlistPicker.target}
            <div data-cursor={targeted ? "panel-playlist-option" : undefined} class="menu-item relative" data-highlighted={targeted && (playlistPicker.touch > 0 || hovered === "panel-playlist-option") ? "" : undefined}>
              <span class="grid size-4 shrink-0 place-items-center"><MusicPlaylistIcon icon={option.icon} size={15} /></span>
              <span class="min-w-0 flex-1 truncate font-medium">{option.name}</span>
              {#if chosen}<Check size={14} />{/if}
              <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">{formatNumber(localization.locale, option.count)}</span>
            </div>
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  /* The event panel's own styles, for the parts the film draws. */
  .panel-root {
    --panel-bg: var(--event-panel-bg);
    --panel-contrast: var(--event-panel-contrast);
    --panel-edge: var(--event-panel-edge);
    --panel-shadow: var(--event-panel-shadow);
    --foreground: var(--event-panel-text);
    --muted-foreground: var(--event-panel-muted-text);
    font-variant-numeric: tabular-nums;
    min-height: 0;
    overflow: hidden;
  }

  .panel-root[data-mobile="true"] {
    --sheet-touch-height: 3rem;
    --sheet-pill-height: 2.375rem;
  }

  .panel-root[data-mobile="true"] [data-control] {
    min-height: var(--sheet-touch-height);
  }

  .panel-root[data-mobile="true"] .section-toggle {
    width: var(--sheet-touch-height);
  }

  .panel-root[data-mobile="true"] .event-identity-controls .event-identity-trigger {
    width: 2.5rem;
    min-width: 2.5rem;
    height: 2.5rem;
    min-height: 2.5rem;
  }

  .panel-root[data-mobile="true"] .time-input-shell {
    min-height: 3rem;
  }

  .date-time-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    column-gap: 0.375rem;
  }

  .date-time-grid[data-stacked] {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    row-gap: 0.125rem;
  }

  .date-time-grid[data-stacked] .time-group {
    grid-column: 1 / -1;
    grid-row: 2;
    justify-self: center;
  }

  .date-chip {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .time-input-shell {
    position: relative;
    display: inline-block;
  }

  .time-input-shell::after {
    content: attr(data-value);
    display: block;
    font: inherit;
    letter-spacing: inherit;
    padding-block: 0.125rem;
    visibility: hidden;
    white-space: pre;
    pointer-events: none;
  }

  .time-input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    font: inherit;
    letter-spacing: inherit;
    color: inherit;
  }

  .title-wrapper::after {
    content: "";
    position: absolute;
    right: 0;
    top: 0;
    bottom: 0;
    width: 24px;
    background: linear-gradient(to right, transparent, var(--panel-bg));
    pointer-events: none;
  }

  .title-wrapper[data-focused]::after {
    opacity: 0;
  }

  /* The Music section's rows, as the event panel lays them out. */
  .music-body {
    container-type: inline-size;
  }

  .music-grid {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 0.375rem 1.25rem;
  }

  .music-grid.phase-columns {
    grid-template-columns: auto minmax(0, 1fr) minmax(0, 1fr);
    column-gap: 0.5rem;
  }

  @container (width < 24rem) {
    .music-grid.phase-columns { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .phase-columns .music-label { grid-column: 1 / -1; margin-top: 0.25rem; }
  }
</style>
