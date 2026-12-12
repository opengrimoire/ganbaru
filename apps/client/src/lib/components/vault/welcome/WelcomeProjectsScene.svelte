<script lang="ts" module>
  import { WELCOME_MIN_CANVAS_W } from "$lib/vault/welcome-canvas";
  import { calendarZoomGridMinutesForPercent, calendarZoomHourHeightForPercent } from "$lib/calendar/zoom-levels";

  /** The Calendar zoom the scene's day is drawn at, zoomed in from the default so the short drawn event reads tall. */
  const SCENE_ZOOM_PERCENT = 150;
  const HOUR_PX = calendarZoomHourHeightForPercent(SCENE_ZOOM_PERCENT);
  /** How the event snaps while it is dragged out, in minutes, as the Calendar snaps at the scene's zoom. */
  const CREATE_SNAP_MINUTES = calendarZoomGridMinutesForPercent(SCENE_ZOOM_PERCENT);

  /** Canvas geometry in logical pixels: a width and a height the room chooses between these bounds. */
  const MIN_CANVAS_W = WELCOME_MIN_CANVAS_W;
  const MAX_CANVAS_W = 920;
  const MIN_CANVAS_H = 470;
  const MAX_CANVAS_H = 650;
  /** The bezel around the canvas, matching the other welcome scenes (`p-1.5`). */
  const BEZEL = 6;

  export const PROJECTS_SCENE_MIN_WIDTH = MIN_CANVAS_W + 2 * BEZEL;
  export const PROJECTS_SCENE_MAX_WIDTH = MAX_CANVAS_W + 2 * BEZEL;
  export const PROJECTS_SCENE_MIN_HEIGHT = MIN_CANVAS_H + 2 * BEZEL;
  export const PROJECTS_SCENE_MAX_HEIGHT = MAX_CANVAS_H + 2 * BEZEL;

  /** The part of the Novel project a scene shows: its event defaults and their event, or its task list. */
  export type WelcomeProjectsScenePart = "defaults" | "tasks";
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import ArrowUpDown from "@lucide/svelte/icons/arrow-up-down";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CornerDownLeft from "@lucide/svelte/icons/corner-down-left";
  import Columns3 from "@lucide/svelte/icons/columns-3";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Users from "@lucide/svelte/icons/users";
  import Feather from "@lucide/svelte/icons/feather";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Heart from "@lucide/svelte/icons/heart";
  import Layers from "@lucide/svelte/icons/layers";
  import List from "@lucide/svelte/icons/list";
  import ListFilter from "@lucide/svelte/icons/list-filter";
  import Bot from "@lucide/svelte/icons/bot";
  import PanelLeft from "@lucide/svelte/icons/panel-left";
  import PanelRight from "@lucide/svelte/icons/panel-right";
  import Plus from "@lucide/svelte/icons/plus";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Save from "@lucide/svelte/icons/save";
  import Search from "@lucide/svelte/icons/search";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import UserRoundPlus from "@lucide/svelte/icons/user-round-plus";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import X from "@lucide/svelte/icons/x";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import MemberRoleChip from "$lib/components/contacts/MemberRoleChip.svelte";
  import MemberRow from "$lib/components/contacts/MemberRow.svelte";
  import CollectionCell from "$lib/components/collections/CollectionCell.svelte";
  import CollectionPropertyIcon from "$lib/components/collections/CollectionPropertyIcon.svelte";
  import CollectionRow from "$lib/components/collections/CollectionRow.svelte";
  import { createCollectionTextMeasurer, type CollectionTextMeasurer } from "$lib/components/collections/text-measure";
  import { collectionRowContentStart, collectionRowIndent } from "$lib/components/collections/row-expansion";
  import MusicPlaylistIcon from "$lib/components/music/builder/MusicPlaylistIcon.svelte";
  import AudioLinesXIcon from "$lib/components/music/soundscape/AudioLinesXIcon.svelte";
  import PriorityFlagIcon from "$lib/components/projects/PriorityFlagIcon.svelte";
  import ProjectStatusBadge from "$lib/components/projects/ProjectStatusBadge.svelte";
  import { projectListColumnKind } from "$lib/components/projects/list/property-kinds";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import WelcomeFilmEventPanel from "$lib/components/vault/welcome/WelcomeFilmEventPanel.svelte";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import WelcomeCursor from "$lib/components/vault/welcome/WelcomeCursor.svelte";
  import WelcomeDayHeaderLabel from "$lib/components/vault/welcome/WelcomeDayHeaderLabel.svelte";
  import WelcomePhoneCalendarCorner from "$lib/components/vault/welcome/WelcomePhoneCalendarCorner.svelte";
  import WelcomePhoneCalendarToolbar, { WELCOME_PHONE_CALENDAR_TOOLBAR_H } from "$lib/components/vault/welcome/WelcomePhoneCalendarToolbar.svelte";
  import WelcomePhoneBottomBar, { WELCOME_PHONE_BOTTOM_BAR_H } from "$lib/components/vault/welcome/WelcomePhoneBottomBar.svelte";
  import WelcomePhoneTopBar from "$lib/components/vault/welcome/WelcomePhoneTopBar.svelte";
  import WelcomeTitleBar, { type WelcomeTitleTab } from "$lib/components/vault/welcome/WelcomeTitleBar.svelte";
  import { welcomeCursorFrame, welcomeCursorHovered, type WelcomeCursorPoint } from "$lib/vault/welcome-cursor";
  import { CALENDAR_SCROLLBAR_TRACK_PX, calendarScrollbarThumb } from "$lib/calendar/timeline-scroll";
  import { GUTTER_WIDTH_PER_TIMEZONE } from "$lib/calendar/timezone-utils";
  import { FALLBACK_COLOR_INDEX, type EventColor } from "$lib/calendar/types";
  import {
    CALENDAR_EVENT_RIGHT_GUTTER_PCT,
    dayNameFormatForWidth,
    EVENT_COLOR_OPTIONS,
    formatTimeRange,
    getEventColor,
    getHourInTimezone,
    getLocalTimezone,
    getPastEventColor,
    getTimezoneInfo,
  } from "$lib/calendar/utils";
  import { SWATCH_GRID_POINTER, SWATCH_GRID_TOUCH, swatchGridMaxColumns } from "$lib/color/swatch-grid";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { COUNT_PRESET_RHYTHMS, pomodoroPresetChoices, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
  import { projectPomodoroSummaryLabel } from "$lib/projects/default-pomodoro";
  import { parseProjectIcon, projectIconDisplayLabel } from "$lib/projects/icons/values";
  import { DEFAULT_FOCUS_ADAPTIVE_PRESET_ENABLED } from "$lib/stores/preference-options";
  import { projectListDateLabel } from "$lib/projects/list/presentation";
  import {
    projectTaskListGridMinWidth,
    projectTaskListGridTemplate,
    projectTaskListGutterWidth,
    projectTaskListLeadingGridTemplate,
    projectTaskListNameTrackWidth,
    type ProjectTaskListGridInput,
    type ProjectTaskListTextStyle,
  } from "$lib/projects/list/view";
  import { DEFAULT_TASK_LIST_COLUMNS } from "$lib/projects/tasks/list-columns";
  import type { ProjectCoreTaskListColumn, ProjectStatus, ProjectStatusCategory } from "$lib/projects/types";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { isThemeCalendarDark, resolveCalendarTokens } from "$lib/themes";
  import { cn } from "$lib/utils";
  import type { EventPanelAnchor } from "$lib/utils/responsive";
  import { pickSelectPopoverGeometry, type SelectPopoverRect } from "$lib/utils/select-popover-position";
  import type { WelcomeEventPanelPicker } from "$lib/vault/welcome-event-panel";
  import { filmWorkday, type FilmSpan } from "$lib/vault/welcome-film";
  import { MUSIC_PLAYLISTS, type MusicScenePlaylist } from "$lib/vault/welcome-music-scene";
  import {
    projectsCellMenuPlace,
    projectsListScrollPx,
    projectsListScrollTargets,
    projectsPalettePlace,
    projectsSettingsOffsets,
    projectsSettingsPlays,
    type Box,
    type ListLayout,
    type SettingsLayout,
  } from "$lib/vault/welcome-projects-layout";
  import {
    PROJECTS_BEATS,
    PROJECTS_CALENDAR_TAB_TARGET,
    PROJECTS_CLOCK,
    PROJECTS_COLOR,
    PROJECTS_CURSOR,
    PROJECTS_PHONE_CALENDAR_TARGET,
    PROJECTS_TOUCH,
    PROJECTS_SETTINGS_SWIPE_ANCHOR,
    PROJECTS_TIMELINE,
    projectsTimeline,
    PROJECTS_DEFAULT_MINUTES,
    PROJECTS_EVENT,
    PROJECTS_LIST_CONTENT_TARGET,
    PROJECTS_PHASES,
    PROJECTS_PLAYLISTS,
    PROJECTS_SETTINGS_CONTENT_TARGET,
    PROJECTS_PRESET,
    PROJECTS_PRIORITY_COLORS,
    PROJECTS_PRIORITY_ORDER,
    PROJECTS_STATUS_COLORS,
    PROJECTS_STATUS_ORDER,
    PROJECTS_TASKS,
    projectsCalendarShown,
    projectsCalendarTabActive,
    projectsDefaultColor,
    projectsDefaultMinutes,
    projectsDefaultPreset,
    projectsEventCreating,
    projectsEventDrawn,
    projectsEventDrawnIn,
    projectsEventMinutes,
    projectsEventName,
    projectsEventNameCaretOn,
    projectsEventNameFocused,
    projectsEventPanelFrame,
    projectsEventPicked,
    projectsEventRail,
    projectsPanelOpen,
    projectsOptionHovered,
    projectsPlaylist,
    projectsSettingsDirty,
    projectsSettingsOpen,
    projectsSettingsPicker,
    projectsSettingsScroll,
    type ProjectsScenePhase,
    type ProjectsScenePriority,
    type ProjectsSceneStatus,
    type ProjectsSceneTaskEntry,
    type ProjectsSettingsTarget,
  } from "$lib/vault/welcome-projects-scene";
  import {
    TASKS_CELL_TARGETS,
    TASKS_CURSOR,
    TASKS_TOUCH,
    TASKS_LIST_SWIPE_ANCHOR,
    TASKS_DESKTOP_TIMELINE,
    TASKS_TIMELINE,
    tasksTimeline,
    TASKS_NEW_PRIORITY,
    TASKS_NEW_STATUS,
    TASKS_NEW_TASK,
    TASKS_SUBTASKS,
    tasksAddActive,
    tasksAdded,
    tasksCaretOn,
    tasksCellHighlighted,
    tasksCellMenu,
    tasksChevronTurn,
    tasksDraft,
    tasksExpanded,
    tasksListScroll,
    tasksNewPriority,
    tasksNewStatus,
    tasksOptionHovered,
    tasksSubtaskAddActive,
    tasksSubtaskCaretOn,
    tasksSubtaskCount,
    tasksSubtaskDraft,
    tasksSubtaskStatus,
    type TasksSceneCell,
  } from "$lib/vault/welcome-tasks-scene";
  import {
    welcomeSwipePlay,
    welcomeTimelineBase,
    welcomeTimelineScript,
    type WelcomeTimeline,
  } from "$lib/vault/welcome-timeline";

  /**
   * One frame of a welcome scene on the Novel project, drawn with the app's own surfaces. With `part` on `defaults`,
   * project settings open from the header in the List view on Event defaults, where the event name is typed, a color, a
   * duration, and a Pomodoro are picked, a playlist is picked for each phase, and the settings are saved and closed, each
   * control scrolled into view before its tap. In the Calendar, an event is then dragged out, and picking Novel in its
   * panel gives it every default just saved. With `part` on `tasks`, a task is typed into the list's add row and added,
   * expanded, and given two subtasks from its add-subtask row, then its status and priority are changed from their cells'
   * menus. Every style is a function of `elapsed`, with no CSS transitions. `timeline` is how this layout plays the part:
   * a phone's finger swipes each scroll with as many drags as keep it inside what it scrolls.
   */
  let {
    part,
    elapsed: realElapsed,
    width,
    height,
    timeline = $bindable(part === "tasks" ? TASKS_TIMELINE : PROJECTS_TIMELINE),
  }: { part: WelcomeProjectsScenePart; elapsed: number; width: number; height: number; timeline?: WelcomeTimeline } = $props();

  /**
   * How this layout plays each part. A phone's finger swipes the list and the settings as far as each scroll needs to
   * go, in drags that keep it inside what it scrolls; the desktop leaves out the time the finger needs around each list
   * scroll. A settings scroll whose control already shows is skipped on both.
   */
  const tasksPlayed = $derived.by(() => {
    if (!mobileShell) return TASKS_DESKTOP_TIMELINE;
    if (!listLayout) return TASKS_TIMELINE;
    const { status, priority } = projectsListScrollTargets(listLayout, mobileShell);
    const room = { extent: listLayout.viewportWidth, anchor: TASKS_LIST_SWIPE_ANCHOR[0], forward: true };
    return tasksTimeline({ status: welcomeSwipePlay(status, room), priority: welcomeSwipePlay(priority - status, room) });
  });
  const defaultsPlayed = $derived.by(() => {
    const offsets = settingsOffsets;
    if (!offsets || !settingsLayout) return PROJECTS_TIMELINE;
    return projectsTimeline(projectsSettingsPlays(offsets, settingsLayout.viewport.height, PROJECTS_SETTINGS_SWIPE_ANCHOR[1], mobileShell));
  });
  const played = $derived<WelcomeTimeline>(part === "tasks" ? tasksPlayed : defaultsPlayed);
  /** The moment of the part's beats this layout plays at the real `elapsed`. */
  const elapsed = $derived(welcomeTimelineBase(played, realElapsed));

  $effect(() => {
    timeline = played;
  });

  /** The time into each part's timeline: the part not shown stays at its start, where none of its moments has happened. */
  const defaultsElapsed = $derived(part === "defaults" ? elapsed : 0);
  const tasksElapsed = $derived(part === "tasks" ? elapsed : 0);
  /** The real time into each part, which its scrolls follow as its timeline plays them. */
  const realDefaultsElapsed = $derived(part === "defaults" ? realElapsed : 0);
  const realTasksElapsed = $derived(part === "tasks" ? realElapsed : 0);

  const localization = getLocalization();
  const { t } = localization;
  const theme = getTheme();
  const preferences = getPreferences();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const showSoundscapes = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.soundscapes");
  const idleDetectionAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "pomodoro.native-idle-detection");

  /** The title bar on desktop, or the phone's top bar, as tall as the Calendar toolbar that replaces it. */
  const TOP_BAR_H = mobileShell ? WELCOME_PHONE_CALENDAR_TOOLBAR_H : 36;
  /** The phone's bottom bar, which desktop does not draw. */
  const BOTTOM_BAR_H = mobileShell ? WELCOME_PHONE_BOTTOM_BAR_H : 0;
  /** The project header, as `--toolbar-h` sizes it on each shell. */
  const HEADER_H = mobileShell ? 56 : 40;
  /** The title bar's end padding, as the title bar draws it. */
  const TITLE_BAR_END_PX = 6;
  /** The project's header icons, as the breadcrumb and the view toolbar draw them. */
  const IDENTITY_ICON_SIZE = 14;
  const IDENTITY_ICON_STROKE_WIDTH = 1.5;
  const TOOL_ICON_SIZE = 14;
  const TOOL_ICON_STROKE_WIDTH = 1.75;
  const MOBILE_ICON_SIZE = 16;
  /** The settings panel's header buttons, as the panel shell draws them. */
  const HEADER_ICON_SIZE = 16;
  const HEADER_ICON_STROKE_WIDTH = 1.75;
  /** The icon of a section heading's text action, such as Add people. */
  const ROW_ACTION_ICON_SIZE = 13;
  /** The project icon in the icon picker's trigger. */
  const ICON_PICKER_ICON_SIZE = 15;
  const ICON_PICKER_ICON_STROKE_WIDTH = 1.8;
  /** The avatar size of the members section's rows. */
  const MEMBER_AVATAR_SIZE = 26;
  /** The avatar size of the list's assignee and reviewer cells, as the people picker draws them there. */
  const PEOPLE_CELL_AVATAR_SIZE = 20;
  /** A phone header icon button, as the project header draws it. */
  const MOBILE_CHROME_BUTTON_CLASS = "mobile-chrome-button flex w-(--mobile-chrome-column) shrink-0 items-center justify-center text-foreground";

  /**
   * Project settings as their dialog sizes them on a desktop: `max-w-xl` wide, at most `46rem` tall, inset by `p-4` and
   * centered, and filling the window below the `sm` breakpoint.
   */
  const DIALOG_MAX_WIDTH = 576;
  const DIALOG_MAX_HEIGHT = 736;
  const DIALOG_INSET = 16;
  const DIALOG_FULL_BELOW_W = 640;
  /** At or below this width the settings rows stack their labels above their controls, as the panel does. */
  const STACKED_ROWS_W = 480;

  /** The playlist picker's width and height caps, as the playlist select sizes it. */
  const PLAYLIST_POPOVER_W = 320;
  const PLAYLIST_POPOVER_MAX_H = 520;

  /** The Calendar's day header and time gutter. */
  const CAL_HEADER_H = 40;
  const GUTTER_W = GUTTER_WIDTH_PER_TIMEZONE;
  /** The Calendar's Focus rail, and the event area it keeps beside it on every event. */
  const RAIL_LEFT = 2;
  const RAIL_W = 6;
  const EVENT_LEFT = RAIL_W + 4;
  const DAY_BORDER_PX = 1;
  const EVENT_GAP_PX = 2;
  const EVENT_TIME_MIN_PX = 32;
  const EVENT_ICONS_MIN_PX = 17;
  /** Where the visible part of the day starts, as if the grid were scrolled so the event sits near the top. */
  const VIEW_START = 9 * 60 + 20;

  /** Palette slots, so the drawing follows the active theme's event colors, as the Calendar film picks them. */
  const BLUE = 18;
  const LAVENDER = 20;
  const EATING = 13;

  type SceneTitle = "readSources" | "lunch" | "teamMeeting";
  type SceneIcon = "music" | "repeat" | "meeting";
  interface SceneEvent {
    start: number;
    end: number;
    color: EventColor;
    title: SceneTitle;
    icons: readonly SceneIcon[];
  }

  const ICON_ORDER: readonly SceneIcon[] = ["music", "repeat", "meeting"];
  /** The rest of the day around the event, clear of the two hours the event grows to. */
  const DAY_EVENTS: readonly SceneEvent[] = [
    { start: 8 * 60 + 30, end: 9 * 60 + 30, color: BLUE, title: "readSources", icons: [] },
    { start: 13 * 60, end: 14 * 60, color: EATING, title: "lunch", icons: ["repeat"] },
    { start: 14 * 60, end: 15 * 60, color: LAVENDER, title: "teamMeeting", icons: ["repeat", "meeting"] },
  ];

  /** Each status a new project seeds, with its category. */
  const STATUS_CATEGORIES: Readonly<Record<ProjectsSceneStatus, ProjectStatusCategory>> = {
    backlog: "not_started",
    todo: "not_started",
    inProgress: "active",
    inReview: "active",
    blocked: "blocked",
    done: "done",
  };

  /** The duration options of Event defaults, as the settings list them, and the one the scene picks. */
  type DurationOption = { value: string; label: string };
  const PICKED_DURATION = String(PROJECTS_DEFAULT_MINUTES);

  const now = new Date();
  const sceneDate = filmWorkday(now);
  const today = isoDay(0);
  const timezone = getLocalTimezone();
  const timezoneLabel = getTimezoneInfo(timezone).acronym;

  const taskColumns: readonly ProjectCoreTaskListColumn[] = DEFAULT_TASK_LIST_COLUMNS;
  const gutter = projectTaskListGutterWidth();
  const contentStart = collectionRowContentStart(gutter);

  const canvasW = $derived(width - 2 * BEZEL);
  const canvasH = $derived(height - 2 * BEZEL);
  const stackedRows = $derived(canvasW <= STACKED_ROWS_W);

  const addActive = $derived(tasksAddActive(tasksElapsed));
  const taskAdded = $derived(tasksAdded(tasksElapsed));
  const newStatus = $derived(tasksNewStatus(tasksElapsed));
  const newPriority = $derived(tasksNewPriority(tasksElapsed));
  const listScroll = $derived(tasksListScroll(realTasksElapsed, mobileShell, tasksPlayed));
  const cellMenu = $derived(tasksCellMenu(tasksElapsed));
  const taskExpanded = $derived(tasksExpanded(tasksElapsed));
  /** The subtasks added so far, with the statuses they have so far. */
  const subtasks = $derived(
    TASKS_SUBTASKS.slice(0, tasksSubtaskCount(tasksElapsed)).map((subtask, index) => ({
      ...subtask,
      status: tasksSubtaskStatus(tasksElapsed, index),
    })),
  );
  const subtaskAddActive = $derived(tasksSubtaskAddActive(tasksElapsed));
  /** The part's pointer, or the phone's touch, and the place the pointer rests on, as a hover sees it. A touch hovers nothing. */
  const cursorScript = $derived(
    welcomeTimelineScript(played, part === "tasks" ? (mobileShell ? TASKS_TOUCH : TASKS_CURSOR) : mobileShell ? PROJECTS_TOUCH : PROJECTS_CURSOR),
  );
  const cursorHovered = $derived(mobileShell ? null : welcomeCursorHovered(cursorScript, realElapsed));
  const cursorAway = $derived(welcomeCursorFrame(cursorScript, realElapsed).away);
  /** The list row and cell a pointer hovers, by their `data-scene-row` and `data-scene-cell` names. */
  interface ListHover {
    row: string | null;
    cell: string | null;
  }
  const NO_LIST_HOVER: ListHover = { row: null, cell: null };
  /** Where the desktop pointer is drawn, as it reports it. */
  let cursorPoint = $state<WelcomeCursorPoint | null>(null);
  /**
   * The list row and cell under the desktop pointer, by their `data-scene-row` and `data-scene-cell` names, found from
   * where the pointer is drawn so every row it rests on or crosses hovers as it would under a real one.
   */
  let listHover = $state<ListHover>(NO_LIST_HOVER);
  /** Whether the status menu is open, for the added task or for its first subtask. */
  const statusMenuOpen = $derived(cellMenu === "status" || cellMenu === "subtaskStatus");
  /** How far the added task's chevron has turned toward pointing down, as the expand toggle turns it. */
  const chevronTurn = $derived(tasksChevronTurn(tasksElapsed));
  const settingsOpen = $derived(projectsSettingsOpen(defaultsElapsed));
  const settingsScroll = $derived(projectsSettingsScroll(realDefaultsElapsed, mobileShell, defaultsPlayed));
  const picker = $derived(projectsSettingsPicker(defaultsElapsed));
  const defaultColor = $derived(projectsDefaultColor(defaultsElapsed));
  const defaultMinutes = $derived(projectsDefaultMinutes(defaultsElapsed));
  const defaultPreset = $derived(projectsDefaultPreset(defaultsElapsed));
  const dirty = $derived(projectsSettingsDirty(defaultsElapsed));
  const eventName = $derived(projectsEventName(defaultsElapsed, t("vaultSetup.projects.eventName")));
  const openPhase = $derived(picker === "focus" || picker === "short-break" || picker === "long-break" ? picker : null);

  const calendarShown = $derived(projectsCalendarShown(defaultsElapsed));
  const calendarTabActive = $derived(projectsCalendarTabActive(defaultsElapsed));
  /** The title bar's tabs: the Calendar's, which the pointer clicks in the scene on defaults, and the Novel project's List view. */
  const titleTabs = $derived<readonly WelcomeTitleTab[]>([
    {
      place: null,
      active: calendarTabActive,
      hovered: cursorHovered === PROJECTS_CALENDAR_TAB_TARGET,
      cursor: PROJECTS_CALENDAR_TAB_TARGET,
    },
    { place: t("projects.tabs.list"), active: !calendarTabActive },
  ]);
  const calendarDark = $derived(isThemeCalendarDark(theme.current));
  const fullEventName = $derived(t("vaultSetup.projects.eventName"));
  const drawnIn = $derived(projectsEventDrawnIn(defaultsElapsed));
  const creating = $derived(projectsEventCreating(defaultsElapsed));
  const eventPicked = $derived(projectsEventPicked(defaultsElapsed));
  const eventPanelOpen = $derived(projectsPanelOpen(defaultsElapsed));
  const rail = $derived(projectsEventRail(defaultsElapsed));
  /** The event's length: snapped as the Calendar snaps while it is dragged out, then the project's default. */
  /** Where the press that drags the event out is, in minutes past its start: on the start line, then smoothly down as the event snaps. */
  const pressMinutes = $derived(projectsEventDrawn(defaultsElapsed) * (PROJECTS_EVENT.drawnEnd - PROJECTS_EVENT.start));
  const eventMinutes = $derived(
    eventPicked
      ? projectsEventMinutes(defaultsElapsed)
      : Math.max(CREATE_SNAP_MINUTES, Math.round(projectsEventMinutes(defaultsElapsed) / CREATE_SNAP_MINUTES) * CREATE_SNAP_MINUTES),
  );
  const viewMinutes = $derived(((canvasH - TOP_BAR_H - BOTTOM_BAR_H - CAL_HEADER_H) / HOUR_PX) * 60);
  const hours = $derived(
    Array.from({ length: Math.ceil(viewMinutes / 60) + 1 }, (_, index) => Math.ceil(VIEW_START / 60) + index)
      .filter((hour) => hour * 60 > VIEW_START && hour * 60 < VIEW_START + viewMinutes),
  );
  const scrollThumb = $derived.by(() => {
    const visibleHeight = canvasH - TOP_BAR_H - BOTTOM_BAR_H - CAL_HEADER_H;
    return calendarScrollbarThumb(
      { scrollTop: (VIEW_START / 60) * HOUR_PX, scrollHeight: 24 * HOUR_PX, clientHeight: visibleHeight },
      visibleHeight,
    );
  });
  const dayFormat = $derived(dayNameFormatForWidth(canvasW - GUTTER_W));
  /** The event panel's anchor: the event as it was drawn, in the day's only column. */
  const panelAnchor = $derived.by<EventPanelAnchor>(() => {
    const columnLeft = GUTTER_W + DAY_BORDER_PX + EVENT_LEFT;
    const blockWidth = ((canvasW - columnLeft) * (100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT)) / 100;
    return {
      x: columnLeft + blockWidth,
      y: TOP_BAR_H + CAL_HEADER_H + y(PROJECTS_EVENT.start),
      width: blockWidth,
      height: px(PROJECTS_EVENT.drawnEnd - PROJECTS_EVENT.start),
    };
  });
  /** The Novel project's icon, which its settings name the way the icon picker does. */
  const NOVEL_ICON = "lucide:feather";
  const NOVEL_ICON_LABEL = projectIconDisplayLabel(parseProjectIcon(NOVEL_ICON));
  /** The event panel's project picker: the groups the Calendar film shows, with Novel in Personal. */
  const eventPicker = $derived<WelcomeEventPanelPicker>({
    groups: [
      { id: "university", icon: "lucide:graduation-cap", label: t("vaultSetup.film.universityGroup") },
      { id: "health", icon: "lucide:apple", label: t("vaultSetup.film.healthGroup") },
      { id: "personal", icon: "lucide:heart", label: t("vaultSetup.film.personalGroup") },
    ],
    projects: [{ id: "novel", icon: NOVEL_ICON, label: t("vaultSetup.projects.project") }],
    group: "personal",
    project: "novel",
  });

  /** The tasks the list shows: the General section's, then the added one with the status and priority it has so far. */
  const tasks = $derived<readonly ProjectsSceneTaskEntry[]>(
    taskAdded ? [...PROJECTS_TASKS, { ...TASKS_NEW_TASK, status: newStatus, priority: newPriority }] : PROJECTS_TASKS,
  );

  /** Whether Project settings fill the whole window, as their dialog does on a phone and on a narrow desktop window. */
  const panelFull = $derived(mobileShell || canvasW < DIALOG_FULL_BELOW_W);

  /** Project settings as their dialog places them: centered over the window, or filling it. */
  const panel = $derived.by<Box>(() => {
    if (panelFull) return { top: 0, left: 0, width: canvasW, height: canvasH };
    const width = Math.min(DIALOG_MAX_WIDTH, canvasW - 2 * DIALOG_INSET);
    const height = Math.min(DIALOG_MAX_HEIGHT, canvasH - 2 * DIALOG_INSET);
    return { top: (canvasH - height) / 2, left: (canvasW - width) / 2, width, height };
  });

  let canvas = $state<HTMLDivElement>();
  let listViewport = $state<HTMLDivElement>();
  let listContent = $state<HTMLDivElement>();
  let statusCell = $state<HTMLSpanElement>();
  let subtaskStatusCell = $state<HTMLSpanElement>();
  let priorityCell = $state<HTMLSpanElement>();
  let statusMenu = $state<HTMLDivElement>();
  let priorityMenu = $state<HTMLDivElement>();
  let settingsPanel = $state<HTMLDivElement>();
  let settingsViewport = $state<HTMLDivElement>();
  let settingsContent = $state<HTMLDivElement>();
  let defaultsSection = $state<HTMLElement>();
  let eventNameTrigger = $state<HTMLSpanElement>();
  let colorTrigger = $state<HTMLDivElement>();
  let durationTrigger = $state<HTMLDivElement>();
  let pomodoroTrigger = $state<HTMLDivElement>();
  let playlistTriggers = $state<Record<ProjectsScenePhase, HTMLDivElement | undefined>>({
    focus: undefined,
    "short-break": undefined,
    "long-break": undefined,
  });
  let palette = $state<HTMLDivElement>();
  let durationMenu = $state<HTMLDivElement>();
  let pomodoroMenu = $state<HTMLDivElement>();
  let playlistMenu = $state<HTMLDivElement>();
  /** Measures cell text in the fonts the list renders, as the List view sizes its columns; replaced when fonts change. */
  let measureTextPx = $state<CollectionTextMeasurer | undefined>(undefined);
  $effect(() => {
    const host = listViewport;
    void preferences.fontFamilyId;
    void preferences.fontScale;
    if (!host) return;
    const refresh = () => {
      measureTextPx = createCollectionTextMeasurer(host);
    };
    refresh();
    const fonts = typeof document === "undefined" ? undefined : document.fonts;
    fonts?.addEventListener("loadingdone", refresh);
    return () => fonts?.removeEventListener("loadingdone", refresh);
  });

  function measureTextRem(text: string, style: ProjectTaskListTextStyle): number | undefined {
    if (!measureTextPx) return undefined;
    const rootFontSize = rootRemPx();
    return measureTextPx(text, style) / rootFontSize;
  }

  /** What the List view fits its columns to with no manual widths: the Novel project's labels, statuses, and dates. */
  const gridInput = $derived<ProjectTaskListGridInput>({
    columns: taskColumns,
    statuses: PROJECTS_STATUS_ORDER.map(sceneStatus),
    nameLabel: t("projects.list.name"),
    sectionLabels: [t("projects.list.general")],
    columnLabel: (column) => columnLabel(column as ProjectCoreTaskListColumn),
    headerIcons: preferences.projectsShowPropertyIcons,
    measureText: measureTextRem,
    priorityLabels: PROJECTS_PRIORITY_ORDER.map(priorityName),
    dateLabel: (_column, date) => projectListDateLabel(date, "locale", localization.locale, today),
    emptyDateLabel: (column) => (column === "start" ? t("projects.detail.noDate") : t("projects.filters.noDueDate")),
    today,
  });
  const gridTemplate = $derived(projectTaskListGridTemplate(gridInput));
  const gridMinWidth = $derived(projectTaskListGridMinWidth(gridInput));
  const leadingGridTemplate = $derived(projectTaskListLeadingGridTemplate(gridInput));
  const nameTrackWidth = $derived(projectTaskListNameTrackWidth(gridInput));
  let listLayout = $state<ListLayout | null>(null);
  /** The list viewport's height and its content's, which grows as the scene on tasks adds rows. */
  let listHeights = $state<{ viewport: number; content: number } | null>(null);
  let settingsLayout = $state<SettingsLayout | null>(null);
  /** Bumped whenever the canvas or the measured content resizes, or fonts finish loading, so the layout is measured again. */
  let layoutTick = $state(0);

  $effect(() => {
    const bump = () => {
      layoutTick += 1;
    };
    const observed = [canvas, listContent, settingsContent].filter((element): element is HTMLDivElement => element !== undefined);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(bump);
    for (const element of observed) observer?.observe(element);
    const fonts = typeof document === "undefined" ? undefined : document.fonts;
    fonts?.addEventListener("loadingdone", bump);
    return () => {
      observer?.disconnect();
      fonts?.removeEventListener("loadingdone", bump);
    };
  });

  /**
   * Measure the list's heights on every frame, so a row the scene adds scrolls the list in the same frame it appears,
   * rather than once a resize is observed, which can land a frame later.
   */
  $effect(() => {
    void elapsed;
    void layoutTick;
    void canvasW;
    void canvasH;
    if (!listViewport || !listContent) return;
    const next = { viewport: listViewport.clientHeight, content: listContent.offsetHeight };
    const current = untrack(() => listHeights);
    if (current?.viewport !== next.viewport || current.content !== next.content) listHeights = next;
  });

  /** Measure the list and the settings once they lay themselves out for the canvas and the language. */
  $effect(() => {
    void layoutTick;
    void canvasW;
    void canvasH;
    void stackedRows;
    void localization.locale;
    if (listViewport && listContent && statusCell && priorityCell && statusMenu && priorityMenu) {
      listLayout = {
        viewportWidth: listViewport.clientWidth,
        contentWidth: listContent.offsetWidth,
        status: listCellBox(statusCell, listViewport, listContent),
        subtaskStatus: subtaskStatusCell ? listCellBox(subtaskStatusCell, listViewport, listContent) : null,
        priority: listCellBox(priorityCell, listViewport, listContent),
        menuWidth: statusMenu.offsetWidth,
        statusMenuHeight: statusMenu.offsetHeight,
        priorityMenuHeight: priorityMenu.offsetHeight,
      };
    }
    const { focus, "short-break": shortBreak, "long-break": longBreak } = playlistTriggers;
    if (
      settingsPanel && settingsViewport && settingsContent && defaultsSection && eventNameTrigger && colorTrigger && durationTrigger
      && pomodoroTrigger && focus && shortBreak && longBreak && palette && durationMenu && pomodoroMenu && playlistMenu
    ) {
      const content = settingsContent;
      settingsLayout = {
        viewport: relBox(settingsViewport, settingsPanel),
        contentHeight: content.offsetHeight,
        defaultsTop: relBox(defaultsSection, content).top,
        controls: {
          name: relBox(eventNameTrigger, content),
          color: relBox(colorTrigger, content),
          duration: relBox(durationTrigger, content),
          pomodoro: relBox(pomodoroTrigger, content),
          focus: relBox(focus, content),
          "short-break": relBox(shortBreak, content),
          "long-break": relBox(longBreak, content),
        },
        paletteWidth: palette.offsetWidth,
        paletteHeight: palette.offsetHeight,
        durationMenuHeight: durationMenu.offsetHeight,
        pomodoroMenuHeight: pomodoroMenu.offsetHeight,
        durationMenuWidth: durationMenu.scrollWidth,
        pomodoroMenuWidth: pomodoroMenu.scrollWidth,
        playlistMenuHeight: Math.min(playlistMenu.scrollHeight, PLAYLIST_POPOVER_MAX_H),
        rem: rootRemPx(),
      };
    }
  });

  /** How far the list has scrolled sideways: until the added task's status is in view, then on until its priority is. */
  const listScrollPx = $derived(listLayout ? projectsListScrollPx(listLayout, listScroll, mobileShell) : 0);

  /**
   * How far the list has scrolled down on the scene on tasks: just enough to keep its last rows in view as rows are
   * added, as the list keeps a focused add field in view.
   */
  const listScrollYPx = $derived(part === "tasks" && listHeights ? Math.max(0, listHeights.content - listHeights.viewport) : 0);

  /** The list content's scroll, sideways and down, as a transform. */
  const listTransform = $derived(
    listScrollPx > 0 || listScrollYPx > 0 ? `translate(${-listScrollPx}px, ${-listScrollYPx}px)` : undefined,
  );

  /**
   * Follow the desktop pointer across the list as it moves and as the list scrolls or changes under it. The rows are
   * read once pending updates reach the page, so a scroll set in this same update is already applied, and a row the
   * scroll is about to carry away is never taken for the one under the pointer.
   */
  $effect(() => {
    void elapsed;
    void listTransform;
    void layoutTick;
    void cursorAway;
    void cellMenu;
    void mobileShell;
    const point = cursorPoint;
    let live = true;
    void tick().then(() => {
      if (!live) return;
      const next = mobileShell ? NO_LIST_HOVER : listHoverAt(point);
      const current = untrack(() => listHover);
      if (next.row !== current.row || next.cell !== current.cell) listHover = next;
    });
    return () => {
      live = false;
    };
  });

  /**
   * The list row and cell under `point`, as a real pointer hovers them: nothing while the pointer has hidden, while a
   * cell menu is open, as the list suppresses hover then, or while something drawn over the list covers the point.
   */
  function listHoverAt(point: WelcomeCursorPoint | null): ListHover {
    if (!point || cursorAway || !canvas || !listViewport || canvasW <= 0) return NO_LIST_HOVER;
    const canvasRect = canvas.getBoundingClientRect();
    if (canvasRect.width === 0) return NO_LIST_HOVER;
    const scale = canvasRect.width / canvasW;
    const x = canvasRect.left + point.x * scale;
    const y = canvasRect.top + point.y * scale;
    const inside = (rect: { left: number; right: number; top: number; bottom: number }) =>
      x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;
    const under = (element: Element) => inside(element.getBoundingClientRect());
    // An open cell menu belongs to its row, so the row stays hovered while the pointer is on the menu or crosses the
    // small gap from the cell to it, which a hand crosses too quickly for the row it passes over to react.
    const openMenu = statusMenuOpen ? statusMenu : cellMenu === "priority" ? priorityMenu : undefined;
    const openCell = cellMenu === null ? undefined : { status: statusCell, subtaskStatus: subtaskStatusCell, priority: priorityCell }[cellMenu];
    if (openMenu && openCell) {
      const menuRect = openMenu.getBoundingClientRect();
      const cellRect = openCell.getBoundingClientRect();
      const reach = {
        left: Math.min(menuRect.left, cellRect.left),
        right: Math.max(menuRect.right, cellRect.right),
        top: Math.min(menuRect.top, cellRect.top),
        bottom: Math.max(menuRect.bottom, cellRect.bottom),
      };
      if (inside(reach)) return { row: openCell.closest<HTMLElement>("[data-scene-row]")?.dataset.sceneRow ?? null, cell: null };
    }
    if (!under(listViewport)) return NO_LIST_HOVER;
    for (const cover of canvas.querySelectorAll("[data-scene-cover]")) {
      if (under(cover) && getComputedStyle(cover).visibility !== "hidden") return NO_LIST_HOVER;
    }
    const row = Array.from(listViewport.querySelectorAll<HTMLElement>("[data-scene-row]")).find(under);
    if (!row) return NO_LIST_HOVER;
    // The list suppresses cell hover while a cell menu is open; what the row reveals on hover still shows.
    const cell = cellMenu === null ? Array.from(row.querySelectorAll<HTMLElement>("[data-scene-cell]")).find(under) : undefined;
    return { row: row.dataset.sceneRow ?? null, cell: cell?.dataset.sceneCell ?? null };
  }

  /** The open cell menu's place, below its cell when it fits there and above it otherwise, as the list's cell menus place themselves. */
  const cellMenuPlace = $derived.by(() => {
    if (!listLayout || !cellMenu) return null;
    const cell = { status: listLayout.status, subtaskStatus: listLayout.subtaskStatus, priority: listLayout.priority }[cellMenu];
    if (!cell) return null;
    return projectsCellMenuPlace({
      cell,
      menuWidth: listLayout.menuWidth,
      menuHeight: statusMenuOpen ? listLayout.statusMenuHeight : listLayout.priorityMenuHeight,
      scrollX: listScrollPx,
      scrollY: listScrollYPx,
      canvasW,
      canvasH,
    });
  });

  /** Where the settings rest for each control, once the settings have laid themselves out. */
  const settingsOffsets = $derived<Record<ProjectsSettingsTarget, number> | null>(
    settingsLayout ? projectsSettingsOffsets(settingsLayout, panel.top, canvasH, mobileShell) : null,
  );

  /** How far the settings have scrolled, easing from one control's rest to the next as each comes up. */
  const settingsScrollPx = $derived.by(() => {
    if (!settingsOffsets) return 0;
    const from = settingsScroll.from ? settingsOffsets[settingsScroll.from] : 0;
    const to = settingsScroll.to ? settingsOffsets[settingsScroll.to] : 0;
    return from + (to - from) * settingsScroll.progress;
  });

  /** A settings control's trigger as a rectangle on the canvas, at the settings' current scroll. */
  function settingsRect(trigger: Box): SelectPopoverRect {
    const layout = settingsLayout;
    const top = panel.top + (layout?.viewport.top ?? 0) + trigger.top - settingsScrollPx;
    const left = panel.left + (layout?.viewport.left ?? 0) + trigger.left;
    return { top, left, right: left + trigger.width, bottom: top + trigger.height, width: trigger.width, height: trigger.height };
  }

  const canvasRect = $derived<SelectPopoverRect>({ top: 0, left: 0, right: canvasW, bottom: canvasH, width: canvasW, height: canvasH });

  /** The open Duration or Pomodoro options, placed as the settings' select places them against the canvas. */
  const selectGeometry = $derived.by(() => {
    if (!settingsLayout || (picker !== "duration" && picker !== "pomodoro")) return null;
    const duration = picker === "duration";
    return pickSelectPopoverGeometry({
      triggerRect: settingsRect(duration ? settingsLayout.controls.duration : settingsLayout.controls.pomodoro),
      boundaryRect: canvasRect,
      contentHeight: duration ? settingsLayout.durationMenuHeight : settingsLayout.pomodoroMenuHeight,
      contentWidth: duration ? settingsLayout.durationMenuWidth : settingsLayout.pomodoroMenuWidth,
      horizontalAlign: duration ? "start" : "end",
    });
  });

  /** The open phase's playlists, placed as the playlist select places them against the canvas. */
  const playlistGeometry = $derived.by(() => {
    if (!settingsLayout || !openPhase) return null;
    return pickSelectPopoverGeometry({
      triggerRect: settingsRect(settingsLayout.controls[openPhase]),
      boundaryRect: canvasRect,
      contentHeight: settingsLayout.playlistMenuHeight,
      contentWidth: PLAYLIST_POPOVER_W,
      horizontalAlign: "end",
    });
  });

  /** The color palette's place: below its trigger when it fits, above it otherwise, and kept on the canvas. */
  const palettePlace = $derived.by(() => {
    if (!settingsLayout || picker !== "color") return null;
    return projectsPalettePlace(settingsRect(settingsLayout.controls.color), settingsLayout, canvasW, canvasH);
  });

  const durationOptions = $derived<DurationOption[]>([
    { value: "default", label: t("projects.settings.defaultDurationNone") },
    { value: "10", label: t("projects.settings.durationMinutes", 10) },
    { value: "15", label: t("projects.settings.durationMinutes", 15) },
    { value: "30", label: t("projects.settings.durationMinutes", 30) },
    { value: "60", label: t("projects.settings.durationHours", 1) },
    { value: "120", label: t("projects.settings.durationHours", 2) },
    { value: "180", label: t("projects.settings.durationHours", 3) },
    { value: "240", label: t("projects.settings.durationHours", 4) },
    { value: "all_day", label: t("projects.settings.defaultDurationAllDay") },
    { value: "custom", label: t("projects.settings.durationCustom") },
  ]);
  const durationValue = $derived(defaultMinutes === null ? "default" : String(defaultMinutes));
  const durationLabel = $derived(durationOptions.find((option) => option.value === durationValue)?.label ?? "");
  const pomodoroLabel = $derived(defaultPreset === null ? t("common.none") : presetLabel(defaultPreset));
  const selectedColor = $derived(defaultColor ?? FALLBACK_COLOR_INDEX);
  const calendarTokens = $derived(resolveCalendarTokens(theme.current));
  const paletteBg = $derived(calendarTokens["--cal-bg"]);
  /** Swatch size and gap of the palette, as the color picker sizes them for a pointer or a touch. */
  const swatchMetrics = mobileShell ? SWATCH_GRID_TOUCH : SWATCH_GRID_POINTER;
  const paletteColumns = swatchGridMaxColumns(EVENT_COLOR_OPTIONS.length);

  /** The project's only member, as the members section names the person using this device. */
  const memberName = $derived(preferences.profileDisplayName.trim() || t("contacts.you"));
  const memberDetail = $derived(preferences.profileDisplayName.trim() ? t("contacts.you") : null);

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

  /**
   * A list cell's place on the canvas with the list unscrolled: its box within the list content, which carries the
   * sideways scroll, from where the list viewport sits. Rendered boxes keep the scene's zoom out, which offsets do not
   * in every webview.
   */
  function listCellBox(cell: HTMLElement, viewport: HTMLElement, content: HTMLElement): Box {
    const inContent = relBox(cell, content);
    const origin = canvas ? relBox(viewport, canvas) : { top: 0, left: 0 };
    return { ...inContent, top: origin.top + inContent.top, left: origin.left + inContent.left };
  }

  function rootRemPx(): number {
    const fontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(fontSize) && fontSize > 0 ? fontSize : 16;
  }

  /** The scene's day shifted by `offset` days, as the canonical date a task column stores. */
  function isoDay(offset: number): string {
    const day = new Date(sceneDate.getFullYear(), sceneDate.getMonth(), sceneDate.getDate() + offset);
    return `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}-${String(day.getDate()).padStart(2, "0")}`;
  }

  function presetLabel(preset: PomodoroPresetKey): string {
    switch (preset) {
      case "adaptive": return t("projects.pomodoro.adaptive");
      case "creative": return t("projects.pomodoro.creative");
      case "balanced": return t("projects.pomodoro.balanced");
      case "deep": return t("projects.pomodoro.deep");
      case "extended": return t("projects.pomodoro.extended");
    }
  }

  function columnLabel(column: ProjectCoreTaskListColumn): string {
    switch (column) {
      case "priority": return t("projects.columns.priority");
      case "estimate": return t("projects.columns.estimate");
      case "start": return t("projects.columns.start");
      case "due": return t("projects.columns.due");
      case "scheduled": return t("projects.columns.scheduled");
      case "dependencies": return t("projects.columns.dependencies");
      case "assignee": return t("projects.columns.assignee");
      case "reviewer": return t("projects.columns.reviewer");
      default: return t("projects.columns.status");
    }
  }

  function statusName(key: ProjectsSceneStatus): string {
    return t(`vaultSetup.projects.status.${key}`);
  }

  /** A status as a new project seeds it, for the list's status badge. */
  function sceneStatus(key: ProjectsSceneStatus): ProjectStatus {
    return {
      id: `scene-${key}`,
      projectId: "scene-novel",
      name: statusName(key),
      category: STATUS_CATEGORIES[key],
      color: PROJECTS_STATUS_COLORS[key],
      orderKey: key,
      terminal: key === "done",
      createdAt: "",
      updatedAt: "",
    };
  }

  function priorityName(key: ProjectsScenePriority): string {
    return t(`projects.priority.${key}`);
  }

  function playlistName(key: MusicScenePlaylist): string {
    return t(`music.builder.defaultPlaylist.${key}`);
  }

  function playlistIcon(key: MusicScenePlaylist): string {
    return MUSIC_PLAYLISTS.find((entry) => entry.key === key)?.icon ?? "";
  }

  function playlistLookup(key: MusicScenePlaylist): { icon: string; name: string } {
    return { icon: playlistIcon(key), name: playlistName(key) };
  }

  function title(key: SceneTitle): string {
    switch (key) {
      case "readSources": return t("vaultSetup.film.readSources");
      case "lunch": return t("vaultSetup.film.lunch");
      case "teamMeeting": return t("vaultSetup.film.teamMeeting");
    }
  }

  function y(minuteOfDay: number): number {
    return ((minuteOfDay - VIEW_START) / 60) * HOUR_PX;
  }

  function px(minutes: number): number {
    return (minutes / 60) * HOUR_PX;
  }

  function clockLabel(minuteOfDay: number): string {
    const hour = Math.floor(minuteOfDay / 60);
    const minute = Math.round(minuteOfDay % 60);
    return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
  }

  function timeRange(start: number, end: number): string {
    return formatTimeRange(clockLabel(start), clockLabel(end), preferences.calendarTimeFormat, "compact");
  }

  function hourLabel(hour: number): string {
    const label = getHourInTimezone(now, hour, timezone, preferences.calendarTimeFormat, "short");
    if (preferences.calendarTimeFormat !== "12h") return label;
    return label.replace(/\b(am|pm)\b$/, (period) => period.toUpperCase());
  }

  function eventColors(color: EventColor | undefined, past: boolean) {
    return preferences.calendarDimPastEvents && past ? getPastEventColor(color, theme.current) : getEventColor(color, theme.current);
  }

  function phaseLabel(phase: ProjectsScenePhase): string {
    if (showSoundscapes) return t(`music.assignment.phase.${phase}`);
    if (phase === "focus") return t("projects.settings.focusPlaylist");
    return phase === "short-break" ? t("projects.settings.shortBreakPlaylist") : t("projects.settings.longBreakPlaylist");
  }

  /**
   * The background of the list cell named `name`: highlighted while the pointer is on it and while the menu of
   * `sceneCell`, the cell the scene taps if it is one, is open, or from that cell's touch on a phone.
   */
  function cellBackground(name: string, sceneCell: TasksSceneCell | null): string {
    const highlighted = mobileShell
      ? sceneCell !== null && tasksCellHighlighted(tasksElapsed, sceneCell)
      : listHover.cell === name || (sceneCell !== null && cellMenu === sceneCell);
    return `background-image: ${highlighted ? "linear-gradient(var(--collection-highlight), var(--collection-highlight))" : "none"}`;
  }

  /**
   * The style of the list row named `name`, which takes the row highlight while the desktop pointer is on it, unless a
   * cell menu is open, as the list suppresses it then.
   */
  function rowStyle(name: string): string | undefined {
    return listHover.row === name && cellMenu === null ? "--collection-row-hover: var(--collection-row-highlight);" : undefined;
  }

  /**
   * Whether the option about to be picked shows as hovered: under the pointer on desktop, or just before its touch lands
   * on a phone, given by `touchHovered`.
   */
  function optionHovered(target: string, touchHovered: boolean): boolean {
    return mobileShell ? touchHovered : cursorHovered === target;
  }
</script>

<!-- An unchecked selection checkbox, always shown, as the list's rows and section headers draw it. -->
{#snippet checkbox()}
  <span class="flex h-7 items-center justify-center" aria-hidden="true">
    <span class="relative inline-grid size-4 shrink-0 place-items-center pointer-coarse:size-5">
      <span class="grid size-full place-items-center rounded-sm border border-foreground/25 text-transparent"></span>
    </span>
  </span>
{/snippet}

{#snippet chevron(open: boolean)}
  <ChevronDown size={13} strokeWidth={2} class={cn("shrink-0 text-muted-foreground", open && "rotate-180")} />
{/snippet}

<!-- A focused text field's caret, as a text input draws it. -->
{#snippet caret()}
  <WelcomeCaret />
{/snippet}

<!-- An empty field's placeholder with its caret drawn over its start, as the list's quick add does, so the blink never moves the text. -->
{#snippet placeholder(label: string, caretOn: boolean)}
  <span class="relative">
    {#if caretOn}<span class="absolute inset-y-0 left-0 flex items-center">{@render caret()}</span>{/if}<span class="text-muted-foreground">{label}</span>
  </span>
{/snippet}

<!--
  A task row of the list, with `depth` 1 for a subtask. A top-level row has the chevron that expands it; `added` marks
  the task the scene on tasks adds, whose chevron and cells the scene taps, and `firstSubtask` its first subtask, whose
  status the scene taps.
-->
{#snippet taskRow(task: ProjectsSceneTaskEntry, added: boolean, depth: number, firstSubtask: boolean)}
  {@const rowName = `task:${task.key}`}
  <div class="list-divider">
    <CollectionRow template={gridTemplate} minWidth={gridMinWidth} {gutter} divider={false} data-scene-row={rowName} style={rowStyle(rowName)}>
      <!-- The selection checkbox and, on a top-level row, the expand toggle, both always shown as the row draws them. -->
      <div class="flex h-full items-center justify-center">{@render checkbox()}</div>
      <div class="flex h-full items-center justify-center">
        {#if depth === 0}
          <span
            data-cursor={added ? "tasks-expand" : undefined}
            data-scene-cell={`${rowName}:expand`}
            class={cn(
              "relative flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground",
              !mobileShell && listHover.cell === `${rowName}:expand` && "bg-accent text-foreground",
            )}
          >
            <ChevronRight
              class="size-3.5"
              style={added && chevronTurn > 0 ? `transform: rotate(${90 * chevronTurn}deg)` : undefined}
              strokeWidth={1.75}
              aria-hidden="true"
            />
          </span>
        {/if}
      </div>
      <CollectionCell data-scene-cell={`${rowName}:name`} style={cellBackground(`${rowName}:name`, null)}>
        <span class="flex w-full min-w-0 items-center gap-1.5" style:padding-left={depth > 0 ? collectionRowIndent(depth) : undefined}>
          <span class="flex h-7 min-w-0 flex-1 items-center"><span class="truncate text-foreground">{t(`vaultSetup.projects.task.${task.key}`)}</span></span>
        </span>
        <!--
          The name cell's Open button, as the row draws it: inline after the title on touch, with only its label on the
          phone, and over the cell's end on the hovered row with a pointer.
        -->
        {#if mobileShell}
          <span class="ml-1 flex h-6 shrink-0 items-center gap-1 rounded-md border border-border bg-popover px-1.5 text-[0.75rem] text-popover-foreground">
            <span>{t("collections.property.open")}</span>
          </span>
        {:else if listHover.row === rowName}
          <span class="absolute top-1/2 right-1 z-10 flex h-6 -translate-y-1/2 items-center gap-1 rounded-md border border-border bg-popover px-1.5 text-[0.75rem] text-popover-foreground">
            <PanelRight class="size-3.5" aria-hidden="true" /><span>{t("collections.property.open")}</span>
          </span>
        {/if}
      </CollectionCell>
      {#each taskColumns as column (column)}
        {#if column === "status"}
          {@const cell = added ? "status" : firstSubtask ? "subtaskStatus" : null}
          <CollectionCell data-scene-cell={`${rowName}:${column}`} style={cellBackground(`${rowName}:${column}`, cell)}>
            {#if added}
              <span bind:this={statusCell} data-cursor={TASKS_CELL_TARGETS.status} class="absolute inset-0"></span>
            {:else if firstSubtask}
              <span bind:this={subtaskStatusCell} data-cursor={TASKS_CELL_TARGETS.subtaskStatus} class="absolute inset-0"></span>
            {/if}
            <div class="pointer-events-none relative z-10 min-w-0 max-w-full">
              <ProjectStatusBadge status={sceneStatus(task.status)} theme={theme.current} label={statusName(task.status)} class="text-[0.733333rem]" />
            </div>
          </CollectionCell>
        {:else if column === "priority"}
          <CollectionCell data-scene-cell={`${rowName}:${column}`} style={cellBackground(`${rowName}:${column}`, added ? "priority" : null)}>
            {#if added}<span bind:this={priorityCell} data-cursor="tasks-priority" class="absolute inset-0"></span>{/if}
            <div class="pointer-events-none relative z-10 min-w-0 max-w-full">
              <span class="flex min-w-0 items-center gap-1.5 text-foreground">
                <PriorityFlagIcon color={PROJECTS_PRIORITY_COLORS[task.priority]} theme={theme.current} size={13} class="shrink-0" />
                <span class="min-w-0 truncate">{priorityName(task.priority)}</span>
              </span>
            </div>
          </CollectionCell>
        {:else}
          <CollectionCell data-scene-cell={`${rowName}:${column}`} style={cellBackground(`${rowName}:${column}`, null)}>
            {#if column === "assignee" || column === "reviewer"}
              <!-- The seeded tasks name the person using this device; a task added from the list starts with nobody. -->
              {#if depth === 0 && !added}
                <span class="flex shrink-0 items-center gap-0.5"><LocalPersonAvatar size={PEOPLE_CELL_AVATAR_SIZE} /></span>
              {/if}
            {:else if column === "start" || column === "due"}
              {@const offset = column === "start" ? task.start : task.due}
              <span class={cn("block min-w-0 truncate", offset === null ? "text-muted-foreground" : "text-foreground")}>
                {offset === null
                  ? (column === "start" ? t("projects.detail.noDate") : t("projects.filters.noDueDate"))
                  : projectListDateLabel(isoDay(offset), "locale", localization.locale, today)}
              </span>
            {/if}
          </CollectionCell>
        {/if}
      {/each}
      <div></div>
    </CollectionRow>
  </div>
{/snippet}

<!--
  An add row, as the list's quick add draws it closed and open: the section's, or a task's add-subtask row inset by
  `indent` like the subtasks it adds. Its label carries the `target` the pointer clicks.
-->
{#snippet addRow(row: { label: string; active: boolean; draft: string; caretOn: boolean; indent: string | undefined; target: string })}
  {@const rowName = `add:${row.target}`}
  <div class="list-divider">
    <CollectionRow template={gridTemplate} minWidth={gridMinWidth} {gutter} divider={false} data-scene-row={rowName} style={rowStyle(rowName)}>
      <div class="col-span-full grid min-w-0 grid-cols-subgrid self-stretch">
        {#if row.active}
          <span class="relative flex min-h-(--collection-table-row-height) min-w-0 items-center gap-1 rounded-md px-2" style:grid-column="3 / -1" style:margin-left={row.indent}>
            <!-- The field reaches the next column and grows with the draft from there, keeping the submit button after it. -->
            <span
              class="grid min-w-0 grid-cols-1 text-collection"
              style:min-width={`max(0px, calc(${nameTrackWidth} - ${row.indent ?? "0px"} - 0.75rem))`}
            >
              <span class="invisible col-start-1 row-start-1 block overflow-hidden whitespace-pre" aria-hidden="true">{`${row.draft || row.label} `}</span>
              <span class="col-start-1 row-start-1 flex min-h-8 w-full min-w-0 items-center text-collection text-foreground">
                <span class="min-w-0 truncate">
                  {#if row.draft}{row.draft}{#if row.caretOn}{@render caret()}{/if}{:else}{@render placeholder(row.label, row.caretOn)}{/if}
                </span>
              </span>
            </span>
            <span class="flex size-8 shrink-0 items-center justify-center rounded-md text-muted-foreground"><CornerDownLeft class="size-4" /></span>
            <span class="rounded-md px-2 py-1 text-[0.8rem] text-muted-foreground">{t("common.cancel")}</span>
          </span>
        {:else}
          <span
            class={cn(
              "col-span-full grid min-h-(--collection-table-row-height) grid-cols-subgrid items-center text-left text-collection",
              listHover.row === rowName ? "text-foreground" : "text-muted-foreground",
            )}
          >
            <span class="flex min-w-0 items-center gap-2 px-2" style:grid-column="3 / -1" style:margin-left={row.indent}>
              <Plus class="size-4 shrink-0" />
              <span class="relative min-w-0" data-cursor={row.target}>
                <span class="block truncate">{row.label}</span>
              </span>
            </span>
          </span>
        {/if}
      </div>
    </CollectionRow>
  </div>
{/snippet}

<!-- A labeled settings row, as the settings' fields and selects lay themselves out. -->
{#snippet settingsRow(label: string, control: import("svelte").Snippet)}
  <div class={cn("flex justify-between px-1 py-1", stackedRows ? "flex-col items-stretch gap-2" : "items-center gap-4")}>
    <span class="min-w-0 flex-1 text-[0.866667rem] text-foreground">
      {label}
    </span>
    {@render control()}
  </div>
{/snippet}

{#snippet selectTrigger(label: string, open: boolean)}
  <span class="flex h-(--control-height) w-full items-center justify-between gap-2 rounded-md border border-border px-2.5 font-medium text-foreground">
    <span class="flex min-w-0 flex-1 items-center gap-1.5"><span class="truncate">{label}</span></span>
    {@render chevron(open)}
  </span>
{/snippet}

{#snippet nameControl()}
  <span class={cn("field flex min-w-0 items-center px-2.5 font-medium text-foreground", stackedRows ? "w-full" : "w-44")}>{t("vaultSetup.projects.project")}</span>
{/snippet}

{#snippet groupControl()}
  <span class={cn("relative min-w-0", stackedRows ? "w-full" : "w-44")}>{@render selectTrigger(t("vaultSetup.film.personalGroup"), false)}</span>
{/snippet}

{#snippet lifecycleControl()}
  <span class={cn("relative min-w-0", stackedRows ? "w-full" : "w-44")}>{@render selectTrigger(t("projects.lifecycle.active"), false)}</span>
{/snippet}

{#snippet iconControl()}
  <span class={cn("flex h-(--control-height) min-w-0 items-center justify-between gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[0.8rem] font-medium text-foreground dark:bg-transparent", stackedRows ? "w-full" : "w-44")}>
    <span class="flex min-w-0 items-center gap-2">
      <Feather size={ICON_PICKER_ICON_SIZE} strokeWidth={ICON_PICKER_ICON_STROKE_WIDTH} class="shrink-0" />
      <span class="truncate">{NOVEL_ICON_LABEL}</span>
    </span>
    {@render chevron(false)}
  </span>
{/snippet}

<!-- A settings section heading, as the Projects settings draw it. -->
{#snippet sectionHeading(label: string)}
  <div class="flex min-h-(--control-height) items-center justify-between gap-3 px-1">
    <h2 class="truncate text-[0.866667rem] font-semibold text-foreground">{label}</h2>
  </div>
{/snippet}

{#snippet eventBlock(
  start: number,
  end: number,
  color: EventColor | undefined,
  label: string,
  past: boolean,
  outline: boolean,
  eventBelow: boolean,
  icons: readonly SceneIcon[],
)}
  {@const colors = outline ? getEventColor(color, theme.current) : eventColors(color, past)}
  {@const shownIcons = px(end - start) >= EVENT_ICONS_MIN_PX ? ICON_ORDER.filter((icon) => icons.includes(icon)) : []}
  <div
    class="absolute left-0 flex overflow-hidden rounded text-[0.8rem] leading-tight"
    style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
    style:top={`${y(start)}px`}
    style:height={`${px(end - start) - (eventBelow ? EVENT_GAP_PX : 0)}px`}
    style:background-color={colors.bg}
    style:color={colors.text}
    style:outline={outline ? `2px solid color-mix(in oklab, ${colors.bg} 65%, ${calendarDark ? "white" : "black"})` : undefined}
    style:z-index={outline ? 10 : 3}
  >
    <div class="relative min-w-0 flex-1 overflow-hidden px-1 py-0.5">
      {#if shownIcons.length > 0}
        <div class="absolute right-1 flex items-center gap-0.5" style:top="5px" style:color={`color-mix(in srgb, ${colors.text} 70%, ${colors.bg})`}>
          {#each shownIcons as icon (icon)}
            {#if icon === "music"}
              <Music size={9} class="shrink-0" />
            {:else if icon === "repeat"}
              <Repeat size={9} class="shrink-0" />
            {:else}
              <Users size={9} class="shrink-0" />
            {/if}
          {/each}
        </div>
      {/if}
      <div class="truncate font-medium" class:pr-5={shownIcons.length > 0}>{label}</div>
      {#if px(end - start) >= EVENT_TIME_MIN_PX}
        <div class="truncate" style:color={`color-mix(in srgb, ${colors.text} 80%, ${colors.bg})`}>{timeRange(start, end)}</div>
      {/if}
    </div>
  </div>
{/snippet}

{#snippet focusRail(start: number, end: number, breaks: readonly FilmSpan[])}
  {@const length = end - start}
  <div
    class="pointer-events-none absolute z-3 overflow-hidden"
    style:left={`${RAIL_LEFT}px`}
    style:width={`${RAIL_W}px`}
    style:top={`${y(start)}px`}
    style:height={`${px(length)}px`}
    style:background-color="var(--cal-timeline-rail)"
    style:border-radius="3px"
  >
    {#each breaks as band, index (index)}
      <div
        class="absolute inset-x-0"
        style:top={`${((band.start - start) / length) * 100}%`}
        style:height={`${((band.end - band.start) / length) * 100}%`}
        style:background-color="var(--cal-timeline-break)"
      ></div>
    {/each}
  </div>
{/snippet}

{#snippet eventNameControl()}
  {@const focused = projectsEventNameFocused(defaultsElapsed)}
  {@const caretOn = projectsEventNameCaretOn(defaultsElapsed)}
  <span bind:this={eventNameTrigger} data-cursor="projects-name" class={cn("field relative flex min-w-0 items-center px-2.5 text-left font-medium text-foreground", stackedRows ? "w-full" : "w-44")}>
    <span class="min-w-0 truncate">
      {#if eventName}{eventName}{#if focused && caretOn}{@render caret()}{/if}{:else}{@render placeholder(t("common.none"), focused && caretOn)}{/if}
    </span>
  </span>
{/snippet}

{#snippet colorControl()}
  <div bind:this={colorTrigger} data-cursor="projects-color" class={cn("relative min-w-0", stackedRows ? "w-full" : "w-44")}>
    <span
      class="flex h-(--control-height) w-full max-w-full items-center justify-between gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[0.8rem] font-medium text-foreground dark:bg-transparent"
    >
      <span class="flex min-w-0 items-center gap-2">
        <span class="h-3.5 w-3.5 shrink-0 rounded-[3px] border border-transparent" style:background-color={getEventColor(selectedColor, theme.current).bg}></span>
        <span class="truncate">{t("calendar.color.eventColorNumber", selectedColor + 1)}</span>
      </span>
      {@render chevron(picker === "color")}
    </span>
  </div>
{/snippet}

{#snippet durationControl()}
  <div bind:this={durationTrigger} data-cursor="projects-duration" class={cn("relative min-w-0", stackedRows ? "w-full" : "w-44")}>
    {@render selectTrigger(durationLabel, picker === "duration")}
  </div>
{/snippet}

{#snippet pomodoroControl()}
  <div bind:this={pomodoroTrigger} data-cursor="projects-pomodoro" class={cn("relative min-w-0", stackedRows ? "w-full" : "w-44")}>
    {@render selectTrigger(pomodoroLabel, picker === "pomodoro")}
  </div>
{/snippet}

<div class="rounded-3xl bg-foreground/6 p-1.5">
  <div
    bind:this={canvas}
    class="relative flex flex-col overflow-hidden rounded-2xl bg-(--cal-bg) text-foreground"
    style:width={`${canvasW}px`}
    style:height={`${canvasH}px`}
  >
    {#if mobileShell}
      <!-- The phone's top bar on the Novel project's List view. -->
      <WelcomePhoneTopBar height={TOP_BAR_H} place={t("projects.tabs.list")} />
    {:else}
      <!-- The title bar's tabs and its utilities. -->
      <WelcomeTitleBar height={TOP_BAR_H} endPadding={TITLE_BAR_END_PX} tabs={titleTabs} />
    {/if}

    <!-- The Novel project's List view. -->
    <div class="relative flex min-h-0 flex-1 flex-col bg-(--cal-bg)">
      {#if mobileShell}
        <div class="flex shrink-0 items-center gap-0 px-(--mobile-chrome-inset)" style:height={`${HEADER_H}px`}>
          <div class="flex h-12 min-w-0 flex-1 items-center">
            <span class={MOBILE_CHROME_BUTTON_CLASS}><PanelLeft size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            <span class="mobile-chrome-button flex min-w-0 items-center justify-start gap-1.5 px-1.5 text-foreground">
              <List size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} class="shrink-0" />
              <span class="min-w-0 truncate text-xs font-medium">{t("projects.tabs.list")}</span>
              <ChevronDown size={11} class="shrink-0" />
            </span>
            <span data-cursor="projects-header-space" class="h-full min-w-0 flex-1"></span>
          </div>
          <span class={MOBILE_CHROME_BUTTON_CLASS}><SlidersHorizontal size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
          <span data-cursor="projects-settings" class={cn("relative", MOBILE_CHROME_BUTTON_CLASS, settingsOpen && "bg-accent")}>
            <Settings2 size={MOBILE_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} />
          </span>
        </div>
      {:else}
        <div class="flex shrink-0 items-center gap-1 px-3" style:height={`${HEADER_H}px`}>
          <span class="flex h-7 min-w-0 items-center gap-0.5 overflow-hidden text-identity font-medium">
            <span class="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5">
              <Heart size={IDENTITY_ICON_SIZE} strokeWidth={IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
              <span class="truncate">{t("vaultSetup.film.personalGroup")}</span>
            </span>
            <span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
            <span class="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5">
              <Feather size={IDENTITY_ICON_SIZE} strokeWidth={IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
              <span class="truncate">{t("vaultSetup.projects.project")}</span>
              <WorkspaceBreadcrumbTerminalIcon kind="chevron" class="shrink-0 text-muted-foreground" />
            </span>
            <span class="grid h-7 w-7 shrink-0 place-items-center rounded-md"><WorkspaceBreadcrumbTerminalIcon kind="plus" /></span>
          </span>
          <span data-cursor="projects-header-space" class="h-full flex-1"></span>
          <span class="flex shrink-0 items-center gap-1">
            <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><ListFilter size={TOOL_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><ArrowUpDown size={TOOL_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><Columns3 size={TOOL_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground"><Layers size={TOOL_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} /></span>
            <span data-cursor="projects-settings" class={cn("relative flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground", settingsOpen && "bg-accent")}>
              <Settings2 size={TOOL_ICON_SIZE} strokeWidth={TOOL_ICON_STROKE_WIDTH} />
            </span>
          </span>
        </div>
      {/if}

      <div bind:this={listViewport} data-cursor="projects-list" class={cn("list-scroll relative min-h-0 flex-1 overflow-hidden", !mobileShell && "pr-2 pb-2")} style:--list-divider-left={contentStart}>
        <div
          bind:this={listContent}
          data-cursor={PROJECTS_LIST_CONTENT_TARGET}
          class="flex w-max min-w-full flex-col gap-5 p-3"
          style:transform={listTransform}
        >
          <section class="flex flex-col" style:min-width={`max(100%, ${gridMinWidth})`}>
            <!-- The section header, whose leading part stays in place as the list scrolls sideways. -->
            <div class="list-divider grid min-h-(--collection-table-row-height) items-center px-1" style:grid-template-columns={gridTemplate} style:min-width={gridMinWidth}>
              <div
                class="grid min-h-(--collection-table-row-height) items-center"
                style:grid-column="1 / span 3"
                style:grid-template-columns={leadingGridTemplate}
                style:transform={listScrollPx > 0 ? `translateX(${listScrollPx}px)` : undefined}
              >
                {@render checkbox()}
                <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground"><ChevronDown size={14} strokeWidth={1.75} /></span>
                <span class="flex min-h-8 min-w-0 flex-1 items-center gap-2 rounded-md px-2">
                  <span class="truncate text-[0.866667rem] font-semibold">{t("projects.list.general")}</span>
                </span>
              </div>
            </div>

            <div class="list-divider">
              <CollectionRow template={gridTemplate} minWidth={gridMinWidth} {gutter} header divider={false}>
                <div></div>
                <div></div>
                <CollectionCell class="gap-1.5">
                  {#if preferences.projectsShowPropertyIcons}
                    <CollectionPropertyIcon kind={projectListColumnKind("name", undefined)} class="size-3.5 shrink-0 text-muted-foreground" />
                  {/if}
                  <span class="truncate">{t("projects.list.name")}</span>
                </CollectionCell>
                {#each taskColumns as column (column)}
                  <CollectionCell class="gap-1.5">
                    {#if preferences.projectsShowPropertyIcons}
                      <CollectionPropertyIcon kind={projectListColumnKind(column, undefined)} class="size-3.5 shrink-0 text-muted-foreground" />
                    {/if}
                    <span class="truncate">{columnLabel(column)}</span>
                  </CollectionCell>
                {/each}
                <div class="grid min-h-(--collection-table-row-height) min-w-0 place-items-center self-stretch text-muted-foreground">
                  <span class="grid size-9 place-items-center"><Plus size={14} strokeWidth={1.75} class="size-3.5" /></span>
                </div>
              </CollectionRow>
            </div>

            {#each tasks as task (task.key)}
              {@const added = task.key === TASKS_NEW_TASK.key}
              {@render taskRow(task, added, 0, false)}
              {#if added && taskExpanded}
                {#each subtasks as subtask, index (subtask.key)}
                  {@render taskRow(subtask, false, 1, index === 0)}
                {/each}
                {@render addRow({
                  label: t("projects.detail.addSubtask"),
                  active: subtaskAddActive,
                  draft: tasksSubtaskDraft(tasksElapsed, TASKS_SUBTASKS.map((entry) => t(`vaultSetup.projects.task.${entry.key}`))),
                  caretOn: tasksSubtaskCaretOn(tasksElapsed),
                  indent: collectionRowIndent(1),
                  target: "tasks-subtask-add",
                })}
              {/if}
            {/each}

            {@render addRow({
              label: t("projects.list.addTaskInSection", t("projects.list.general")),
              active: addActive,
              draft: tasksDraft(tasksElapsed, t("vaultSetup.projects.task.draftChapter")),
              caretOn: tasksCaretOn(tasksElapsed),
              indent: undefined,
              target: "tasks-add",
            })}
          </section>

          <!-- The add section row, whose leading part stays in place as the list scrolls sideways. -->
          <div class="grid min-h-(--collection-table-row-height) items-center px-1 text-collection" style:grid-template-columns={gridTemplate} style:min-width={`max(100%, ${gridMinWidth})`}>
            <div
              class="grid items-center"
              style:grid-column="1 / span 3"
              style:grid-template-columns={leadingGridTemplate}
              style:transform={listScrollPx > 0 ? `translateX(${listScrollPx}px)` : undefined}
            >
              <div></div>
              <div></div>
              <div class="relative flex min-h-8 min-w-0 items-center gap-2 px-2 text-muted-foreground">
                <span class="flex h-5 w-5 shrink-0 items-center justify-center"><Plus size={15} strokeWidth={1.75} /></span>
                <span class="truncate">{t("projects.header.addSection")}</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!--
        The Calendar's day, as the Calendar film draws it, where the drawn event takes the Novel project's defaults. A
        phone's Calendar is a section of its own, so its toolbar takes the place of the Projects section's top bar.
      -->
      {#if calendarShown > 0}
        <div
          data-scene-cover
          class="absolute inset-0 z-45 flex flex-col bg-(--cal-bg)"
          style:top={mobileShell ? `${-TOP_BAR_H}px` : undefined}
          style:opacity={calendarShown < 1 ? calendarShown : undefined}
        >
          {#if mobileShell}
            <WelcomePhoneCalendarToolbar date={sceneDate} viewLabel="1d" />
            <WelcomePhoneCalendarCorner />
          {/if}
          <div class="flex shrink-0 border-b border-sidebar" style:height={`${CAL_HEADER_H}px`}>
            <span class="flex shrink-0 items-center justify-center text-[0.866667rem]" style:width={`${GUTTER_W}px`}>{timezoneLabel}</span>
            <WelcomeDayHeaderLabel date={sceneDate} format={dayFormat} />
          </div>

          <div class="relative flex min-h-0 flex-1 overflow-hidden">
            {#if scrollThumb.height > 0}
              <div class="absolute inset-y-0 right-0 z-48" style:width={`${CALENDAR_SCROLLBAR_TRACK_PX}px`}>
                <div
                  class="absolute inset-x-0.5 rounded-full"
                  style:top={`${scrollThumb.top}px`}
                  style:height={`${scrollThumb.height}px`}
                  style:background-color="var(--cal-scrollbar-thumb, var(--muted))"
                ></div>
              </div>
            {/if}
            <div class="relative shrink-0" style:width={`${GUTTER_W}px`}>
              {#each hours as hour (hour)}
                <span
                  class="absolute -translate-x-1/2 whitespace-nowrap text-[0.733333rem] leading-none antialiased"
                  style:top={`calc(${y(hour * 60)}px - 0.45em)`}
                  style:left={preferences.calendarTimeFormat === "12h" ? "calc(50% - 0.2px)" : "50%"}
                  style:color="var(--cal-time-label)"
                >{hourLabel(hour)}</span>
              {/each}
            </div>

            <div class="relative min-w-0 flex-1" style:border-left="1px solid var(--cal-gridline)">
              <div class="pointer-events-none absolute inset-0 z-1">
                {#each hours as hour (hour)}
                  <div class="absolute inset-x-0 h-0 border-b border-(--cal-gridline)" style:top={`${y(hour * 60)}px`}></div>
                {/each}
              </div>

              {#if rail}
                {@render focusRail(rail.start, rail.end, rail.breaks)}
              {/if}

              <div class="absolute inset-y-0 right-0" style:left={`${EVENT_LEFT}px`}>
                {#each DAY_EVENTS as event (event.start)}
                  {@render eventBlock(
                    event.start,
                    event.end,
                    event.color,
                    title(event.title),
                    event.end <= PROJECTS_CLOCK,
                    false,
                    DAY_EVENTS.some((other) => other.start === event.end),
                    event.icons,
                  )}
                {/each}
                {#if creating}
                  {@render eventBlock(
                    PROJECTS_EVENT.start,
                    PROJECTS_EVENT.start + eventMinutes,
                    eventPicked ? PROJECTS_COLOR : undefined,
                    eventPicked ? fullEventName : t("calendar.event.noTitle"),
                    false,
                    true,
                    false,
                    eventPicked ? ["music"] : [],
                  )}
                {:else if drawnIn}
                  {@render eventBlock(
                    PROJECTS_EVENT.start,
                    PROJECTS_EVENT.start + PROJECTS_DEFAULT_MINUTES,
                    PROJECTS_COLOR,
                    fullEventName,
                    false,
                    false,
                    false,
                    ["music"],
                  )}
                {/if}

                <!--
                  Where the pointer or the touch presses on the empty slot and drags the event out: its bottom edge
                  follows the drag smoothly while the event snaps to the grid.
                -->
                {#if defaultsElapsed < PROJECTS_BEATS.panelOpen}
                  <span
                    data-cursor="projects-drag"
                    class="pointer-events-none absolute left-0"
                    style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
                    style:top={`${y(PROJECTS_EVENT.start)}px`}
                    style:height={`${px(pressMinutes)}px`}
                  ></span>
                {/if}

                <!-- The drawn event's resize knobs, as a phone shows them from the start of the drawing until Save. -->
                {#if mobileShell && creating}
                  <div
                    class="pointer-events-none absolute left-0"
                    style:width={`${100 - CALENDAR_EVENT_RIGHT_GUTTER_PCT}%`}
                    style:top={`${y(PROJECTS_EVENT.start)}px`}
                    style:height={`${px(eventMinutes)}px`}
                    style:z-index="11"
                    style:--knob-color={getEventColor(eventPicked ? PROJECTS_COLOR : undefined, theme.current).bg}
                  >
                    <div class="resize-knob absolute top-0 left-0"></div>
                    <div class="resize-knob absolute right-0 bottom-0"></div>
                  </div>
                {/if}
              </div>

              <div class="pointer-events-none absolute inset-x-0" style:top={`${y(PROJECTS_CLOCK)}px`} style:z-index="46">
                <div class="absolute size-2.5 shrink-0 rounded-full" style:background-color="var(--cal-current-time)" style:left="-5px" style:top="-5px"></div>
                <div class="absolute inset-x-0 h-[2.3px]" style:background-color="var(--cal-current-time)" style:top="-1.15px"></div>
              </div>
            </div>
          </div>
        </div>
      {/if}
    </div>

    {#if mobileShell}
      <!-- The phone's bottom bar, in the Projects section until the scene taps the Calendar. -->
      <WelcomePhoneBottomBar
        current={calendarTabActive ? "calendar" : "projects"}
        cursors={{ calendar: PROJECTS_PHONE_CALENDAR_TARGET }}
      />
    {/if}

    {#if part === "tasks"}
      <!--
        The status menu, which opens for the added task and then for its first subtask, and the priority menu. Both stay
        laid out while hidden so their size is known before they open.
      -->
      {@const menuStatus = cellMenu === "subtaskStatus" ? (subtasks[0]?.status ?? newStatus) : newStatus}
      <div
        bind:this={statusMenu}
        data-scene-cover
        class="surface-floating surface-floating-body absolute z-40 w-44"
        style:left={`${statusMenuOpen && cellMenuPlace ? cellMenuPlace.left : 0}px`}
        style:top={`${statusMenuOpen && cellMenuPlace ? cellMenuPlace.top : 0}px`}
        style:visibility={statusMenuOpen && cellMenuPlace ? undefined : "hidden"}
      >
        {#each PROJECTS_STATUS_ORDER as status (status)}
          {@const picked = status === TASKS_NEW_STATUS}
          {@const pickHovered = tasksOptionHovered(tasksElapsed, "status") || tasksOptionHovered(tasksElapsed, "subtaskStatus")}
          <span data-cursor={picked ? "tasks-status-option" : undefined} class={cn("menu-item relative justify-between", picked && optionHovered("tasks-status-option", pickHovered) && "bg-accent")}>
            <ProjectStatusBadge status={sceneStatus(status)} theme={theme.current} label={statusName(status)} class="text-[0.733333rem]" />
            {#if status === menuStatus}<Check size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />{/if}
          </span>
        {/each}
      </div>

      <div
        bind:this={priorityMenu}
        data-scene-cover
        class="surface-floating surface-floating-body absolute z-40 w-44"
        style:left={`${cellMenu === "priority" && cellMenuPlace ? cellMenuPlace.left : 0}px`}
        style:top={`${cellMenu === "priority" && cellMenuPlace ? cellMenuPlace.top : 0}px`}
        style:visibility={cellMenu === "priority" && cellMenuPlace ? undefined : "hidden"}
      >
        {#each PROJECTS_PRIORITY_ORDER as priority (priority)}
          {@const picked = priority === TASKS_NEW_PRIORITY}
          <span data-cursor={picked ? "tasks-priority-option" : undefined} class={cn("menu-item relative justify-between", picked && optionHovered("tasks-priority-option", tasksOptionHovered(tasksElapsed, "priority")) && "bg-accent")}>
            <span class="flex min-w-0 items-center gap-1.5 text-foreground">
              <PriorityFlagIcon color={PROJECTS_PRIORITY_COLORS[priority]} theme={theme.current} size={13} class="shrink-0" />
              <span class="min-w-0 truncate">{priorityName(priority)}</span>
            </span>
            {#if priority === newPriority}<Check size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" />{/if}
          </span>
        {/each}
      </div>
    {/if}

    {#if part === "defaults"}
      <!-- Project settings, as the header's settings button opens their dialog. They stay laid out while hidden so they can be measured. -->
      <div data-scene-cover class="surface-backdrop absolute inset-0 z-50" style:visibility={settingsOpen ? undefined : "hidden"}></div>
      <div
        bind:this={settingsPanel}
        data-scene-cover
        class="absolute z-50"
        style:left={`${panel.left}px`}
        style:top={`${panel.top}px`}
        style:width={`${panel.width}px`}
        style:height={`${panel.height}px`}
        style:visibility={settingsOpen ? undefined : "hidden"}
      >
        <div class={cn("flex h-full min-h-0 flex-col overflow-hidden", panelFull ? "bg-card text-card-foreground" : "surface-dialog")}>
          <div class="flex shrink-0 items-center gap-2 px-3 pt-2 pb-1">
            <span class="min-w-0 flex-1 truncate text-[0.866667rem] font-semibold">{t("projects.settings.title")}</span>
            <span class="flex size-8 min-h-(--control-height) min-w-(--control-height) shrink-0 items-center justify-center rounded-md text-muted-foreground">
              <RotateCcw size={HEADER_ICON_SIZE} strokeWidth={HEADER_ICON_STROKE_WIDTH} />
            </span>
            <span data-cursor="projects-close" class="relative flex size-8 min-h-(--control-height) min-w-(--control-height) shrink-0 items-center justify-center rounded-md text-muted-foreground">
              <X size={HEADER_ICON_SIZE} strokeWidth={HEADER_ICON_STROKE_WIDTH} />
            </span>
          </div>

          <div bind:this={settingsViewport} data-cursor="projects-settings-scroll" class="relative min-h-0 flex-1 overflow-hidden">
            <div
              bind:this={settingsContent}
              data-cursor={PROJECTS_SETTINGS_CONTENT_TARGET}
              class="relative flex flex-col gap-3 px-3 pt-1 pb-3 text-panel"
              style:transform={settingsScrollPx > 0 ? `translateY(${-settingsScrollPx}px)` : undefined}
            >
              <section class="flex flex-col gap-2">
                <div class="h-px bg-border/70"></div>
                <div class="flex flex-col gap-1.5">
                  <div class="flex min-w-0 items-center gap-1">
                    <div class="min-w-0 flex-1">{@render sectionHeading(t("projects.settings.identity"))}</div>
                    <span class="row-text-action"><Star size={ROW_ACTION_ICON_SIZE} /><span>{t("common.addToFavorites")}</span></span>
                  </div>
                  <div class="flex flex-col gap-1.5">
                    {@render settingsRow(t("projects.settings.name"), nameControl)}
                    {@render settingsRow(t("projects.settings.icon"), iconControl)}
                    {@render settingsRow(t("projects.settings.group"), groupControl)}
                    {@render settingsRow(t("projects.settings.lifecycle"), lifecycleControl)}
                  </div>
                </div>
              </section>

              <div class="h-px bg-border/70"></div>

              <section class="flex flex-col gap-2">
                <div class="flex min-w-0 items-center gap-1">
                  <div class="min-w-0 flex-1">{@render sectionHeading(t("projects.settings.members.heading"))}</div>
                  <span class="row-text-action"><UserRoundPlus size={ROW_ACTION_ICON_SIZE} /><span>{t("projects.settings.members.addPeople")}</span></span>
                </div>
                <ul class="-mx-0.5 grid">
                  <MemberRow name={memberName} detail={memberDetail}>
                    {#snippet avatar()}<LocalPersonAvatar size={MEMBER_AVATAR_SIZE} />{/snippet}
                    {#snippet trailing()}<MemberRoleChip label={t("contacts.role.owner")} />{/snippet}
                  </MemberRow>
                </ul>
              </section>

              <div class="h-px bg-border/70"></div>

              <section class="flex flex-col gap-2">
                <div class="flex min-w-0 items-center gap-1">
                  <div class="min-w-0 flex-1">{@render sectionHeading(t("projects.settings.agents.heading"))}</div>
                  <span class="row-text-action"><Bot size={ROW_ACTION_ICON_SIZE} /><span>{t("projects.settings.agents.add")}</span></span>
                </div>
                <p class="px-1 text-panel-detail text-muted-foreground">{t("projects.settings.agents.empty")}</p>
              </section>

              <div class="h-px bg-border/70"></div>

              {#if !mobileShell}
                <section class="flex flex-col gap-2">
                  <div class="flex items-center justify-between gap-2">
                    {@render sectionHeading(t("projects.settings.workingFolders.title"))}
                    <span class="flex min-h-(--control-height) shrink-0 items-center gap-1.5 rounded-md px-1.5 text-[0.733333rem] text-muted-foreground">
                      <FolderPlus size={14} strokeWidth={1.75} />{t("projects.settings.workingFolders.addExisting")}
                    </span>
                  </div>
                  <div class="flex flex-col gap-1.5">
                    <div class={cn("flex min-w-0 justify-between px-1 py-1", stackedRows ? "flex-col items-stretch gap-2" : "items-center gap-4")}>
                      <div class="flex min-w-0 flex-1 items-center gap-1.5">
                        <span class="block min-w-0 truncate text-[0.866667rem] text-foreground">{t("vaultSetup.projects.project")}</span>
                        <span class="inline-flex size-6 shrink-0 items-center justify-center text-muted-foreground"><Ellipsis strokeWidth={1.75} class="size-3.5" /></span>
                      </div>
                      <span class={cn("min-w-0 shrink-0", stackedRows ? "w-full" : "w-44")}>
                        <span class="flex h-(--control-height) w-full items-center justify-between gap-2 rounded-md border border-border px-2.5 font-medium text-foreground">
                          <span class="flex min-w-0 flex-1 items-center gap-1.5">
                            <WandSparkles size={14} strokeWidth={1.75} class="shrink-0 text-muted-foreground" />
                            <span class="truncate">{t("projects.settings.workingFolders.providerAutomatic")}</span>
                          </span>
                          {@render chevron(false)}
                        </span>
                      </span>
                    </div>
                  </div>
                </section>

                <div class="h-px bg-border/70"></div>
              {/if}

              <section bind:this={defaultsSection} class="flex flex-col gap-1.5">
                {@render sectionHeading(t("projects.settings.defaults"))}
                <div class="flex flex-col gap-1.5">
                  {@render settingsRow(t("projects.settings.defaultEventName"), eventNameControl)}
                  {@render settingsRow(t("projects.settings.color"), colorControl)}
                  {@render settingsRow(t("projects.settings.defaultDuration"), durationControl)}
                  {@render settingsRow(t("projects.settings.defaultPomodoro"), pomodoroControl)}
                  {#if idleDetectionAvailable}
                    <div class="flex items-center justify-between gap-4 px-1 py-1">
                      <span class="min-w-0 flex-1 text-[0.866667rem] text-foreground">{t("projects.settings.useGlobalIdleSettings")}</span>
                      <span class={cn("inline-flex shrink-0 items-center rounded-full border border-primary bg-primary p-0.5", mobileShell ? "h-7 w-12" : "h-6 w-10")}>
                        <span class={cn("block rounded-full bg-background", mobileShell ? "size-5.5 translate-x-5" : "size-4.5 translate-x-4")}></span>
                      </span>
                    </div>
                  {/if}
                  <div class="phase-music">
                    <div class={cn("phase-music-grid", showSoundscapes && "with-sounds")}>
                      {#each PROJECTS_PHASES as phase (phase)}
                        {@const playlist = projectsPlaylist(defaultsElapsed, phase)}
                        <span class="phase-music-label min-w-0 truncate text-[0.866667rem] text-foreground">{phaseLabel(phase)}</span>
                        <div bind:this={playlistTriggers[phase]} data-cursor={`projects-${phase}`} class="relative min-w-0">
                          <span class="flex h-(--control-height) w-full min-w-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 text-left text-[0.8rem] font-medium text-foreground dark:bg-transparent">
                            {#if playlist === null}
                              <VolumeX size={14} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
                            {:else}
                              <span class="grid size-3.5 shrink-0 place-items-center text-muted-foreground"><MusicPlaylistIcon icon={playlistIcon(playlist)} size={14} strokeWidth={1.5} /></span>
                            {/if}
                            <span class="min-w-0 flex-1 truncate">{playlist === null ? t("common.none") : playlistName(playlist)}</span>
                            {@render chevron(openPhase === phase)}
                          </span>
                        </div>
                        {#if showSoundscapes}
                          <span class="flex h-(--control-height) w-full min-w-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 text-[0.8rem] font-medium text-foreground dark:bg-transparent">
                            <AudioLinesXIcon size={14} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
                            <span class="min-w-0 flex-1 truncate">{t("common.none")}</span>
                            {@render chevron(false)}
                          </span>
                        {/if}
                      {/each}
                    </div>
                  </div>
                </div>
              </section>

              <section class="flex flex-col gap-0.5">
                <div class="mb-1.5 h-px bg-border/70"></div>
                <span class="menu-item menu-item-destructive">
                  <Trash2 />
                  <span>{t("projects.sidebar.deleteProject")}</span>
                </span>
              </section>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-2 px-3 pt-1 pb-2">
            <span class="flex-1"></span>
            <span
              data-cursor="projects-save"
              class={cn(
                "relative flex h-8 min-h-(--control-height) shrink-0 items-center gap-1.5 rounded-md px-2 text-[0.8rem] font-medium",
                dirty ? "bg-primary text-primary-foreground" : "bg-secondary text-muted-foreground",
              )}
            >
              <Save size={14} strokeWidth={1.75} />
              <span>{t("projects.settings.save")}</span>
            </span>
          </div>
        </div>
      </div>

      <!-- The color palette, as the color picker draws it over the settings. It stays laid out while hidden so its size is known. -->
      <div
        bind:this={palette}
        data-scene-cover
        class="surface-floating absolute z-60 grid p-2"
        style:left={`${palettePlace?.left ?? 0}px`}
        style:top={`${palettePlace?.top ?? 0}px`}
        style:grid-template-columns={`repeat(${paletteColumns}, ${swatchMetrics.swatchRem}rem)`}
        style:gap={`${swatchMetrics.gapRem}rem`}
        style:background-color={paletteBg}
        style:color={calendarTokens["--cal-time-label"]}
        style:visibility={palettePlace ? undefined : "hidden"}
      >
        {#each EVENT_COLOR_OPTIONS as option (option)}
          {@const swatch = getEventColor(option, theme.current)}
          <span
            data-cursor={option === PROJECTS_COLOR ? "projects-color-option" : undefined}
            class="flex aspect-square items-center justify-center rounded-full"
            style:background-color={swatch.bg}
            style:color={swatch.text}
          >
            {#if selectedColor === option}<Check size={mobileShell ? 16 : 12} strokeWidth={2.5} />{/if}
          </span>
        {/each}
      </div>

      <!-- The Duration and Pomodoro options. Both stay laid out while hidden so their size is known before they open. -->
      <div
        bind:this={durationMenu}
        data-scene-cover
        class="surface-floating absolute z-60 flex flex-col overflow-hidden"
        style:left={`${selectGeometry && picker === "duration" ? selectGeometry.left : 0}px`}
        style:top={`${selectGeometry && picker === "duration" ? selectGeometry.top : 0}px`}
        style:min-width={selectGeometry && picker === "duration" ? `${selectGeometry.minWidth}px` : "max-content"}
        style:max-width={selectGeometry && picker === "duration" ? `${selectGeometry.maxWidth}px` : "max-content"}
        style:max-height={selectGeometry && picker === "duration" ? `${selectGeometry.maxHeight}px` : undefined}
        style:visibility={picker === "duration" ? undefined : "hidden"}
      >
        <div class="surface-floating-body min-h-0 overflow-hidden">
          {#each durationOptions as option (option.value)}
            {@const picked = option.value === PICKED_DURATION}
            <span data-cursor={picked ? "projects-duration-option" : undefined} class={cn("menu-item relative justify-between gap-3", picked && optionHovered("projects-duration-option", projectsOptionHovered(defaultsElapsed, "duration")) && "bg-accent")}>
              <span class="flex min-w-0 flex-1 items-center gap-1.5"><span class="truncate">{option.label}</span></span>
              {#if option.value === durationValue}<Check size={12} strokeWidth={2.5} class="shrink-0" />{/if}
            </span>
          {/each}
        </div>
      </div>

      <div
        bind:this={pomodoroMenu}
        data-scene-cover
        class="surface-floating absolute z-60 flex flex-col overflow-hidden"
        style:left={`${selectGeometry && picker === "pomodoro" ? selectGeometry.left : 0}px`}
        style:top={`${selectGeometry && picker === "pomodoro" ? selectGeometry.top : 0}px`}
        style:width={selectGeometry && picker === "pomodoro" && selectGeometry.width !== null ? `${selectGeometry.width}px` : undefined}
        style:min-width={selectGeometry && picker === "pomodoro" ? `${selectGeometry.minWidth}px` : "max-content"}
        style:max-width={selectGeometry && picker === "pomodoro" ? `${selectGeometry.maxWidth}px` : "max-content"}
        style:max-height={selectGeometry && picker === "pomodoro" ? `${selectGeometry.maxHeight}px` : undefined}
        style:visibility={picker === "pomodoro" ? undefined : "hidden"}
      >
        <div class="surface-floating-body min-h-0 overflow-hidden">
          <span class="menu-item justify-between gap-3">
            <span class="grid min-w-0 flex-1 grid-cols-[minmax(max-content,1fr)_max-content] items-center gap-4"><span class="truncate">{t("common.none")}</span></span>
          </span>
          {#each pomodoroPresetChoices(DEFAULT_FOCUS_ADAPTIVE_PRESET_ENABLED) as preset (preset)}
            {@const picked = preset === PROJECTS_PRESET}
            <span data-cursor={picked ? "projects-pomodoro-option" : undefined} class={cn("menu-item relative justify-between gap-3", picked && optionHovered("projects-pomodoro-option", projectsOptionHovered(defaultsElapsed, "pomodoro")) && "bg-accent")}>
              <span class="grid min-w-0 flex-1 grid-cols-[minmax(max-content,1fr)_max-content] items-center gap-4">
                <span class="truncate">{presetLabel(preset)}</span>
                <span class="max-w-72 justify-self-end truncate text-panel-detail text-muted-foreground">{projectPomodoroSummaryLabel(COUNT_PRESET_RHYTHMS[preset])}</span>
              </span>
            </span>
          {/each}
          <span class="menu-item justify-between gap-3">
            <span class="grid min-w-0 flex-1 grid-cols-[minmax(max-content,1fr)_max-content] items-center gap-4"><span class="truncate">{t("calendar.pomodoro.custom")}</span></span>
          </span>
        </div>
      </div>

      <!-- The open phase's playlists, as the playlist select lists them. It stays laid out while hidden so its height is known. -->
      <div
        bind:this={playlistMenu}
        data-scene-cover
        class="surface-floating absolute z-60 flex min-h-0 flex-col overflow-hidden"
        style:left={`${playlistGeometry?.left ?? 0}px`}
        style:top={`${playlistGeometry?.top ?? 0}px`}
        style:width={`${playlistGeometry?.width ?? PLAYLIST_POPOVER_W}px`}
        style:max-width={playlistGeometry ? `${playlistGeometry.maxWidth}px` : undefined}
        style:max-height={`${Math.min(playlistGeometry?.maxHeight ?? PLAYLIST_POPOVER_MAX_H, PLAYLIST_POPOVER_MAX_H)}px`}
        style:visibility={playlistGeometry ? undefined : "hidden"}
      >
        <div class="shrink-0 px-1.5 pt-1.5">
          <span class="field flex items-center gap-1.5">
            <Search size={13} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
            <span class="min-w-0 flex-1 truncate text-muted-foreground">{t("music.assignment.searchPlaylists")}</span>
          </span>
        </div>
        <div class="surface-floating-body min-h-0 flex-1 overflow-hidden">
          <span class="menu-item">
            <VolumeX size={15} strokeWidth={1.75} />
            <span class="min-w-0 flex-1 truncate font-medium">{t("common.none")}</span>
            {#if openPhase && projectsPlaylist(defaultsElapsed, openPhase) === null}<Check size={14} />{/if}
          </span>
          {#each MUSIC_PLAYLISTS as entry (entry.key)}
            {@const picked = openPhase !== null && PROJECTS_PLAYLISTS[openPhase] === entry.key}
            <span data-cursor={picked && openPhase ? `projects-${openPhase}-option` : undefined} class={cn("menu-item relative", picked && openPhase && optionHovered(`projects-${openPhase}-option`, projectsOptionHovered(defaultsElapsed, openPhase)) && "bg-accent")}>
              <span class="grid size-4 shrink-0 place-items-center"><MusicPlaylistIcon icon={entry.icon} size={15} /></span>
              <span class="min-w-0 flex-1 truncate font-medium">{playlistName(entry.key)}</span>
              <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">{formatNumber(localization.locale, entry.tracks)}</span>
            </span>
          {/each}
        </div>
      </div>

      <!-- The event panel, where picking the Novel project gives the drawn event the defaults just saved. -->
      {#if eventPanelOpen}
        <WelcomeFilmEventPanel
          frame={projectsEventPanelFrame(defaultsElapsed, fullEventName, playlistLookup)}
          canvasWidth={canvasW}
          canvasHeight={canvasH}
          titleBarHeight={TOP_BAR_H}
          anchor={panelAnchor}
          date={sceneDate}
          start={PROJECTS_EVENT.start}
          end={PROJECTS_EVENT.start + (eventPicked ? PROJECTS_DEFAULT_MINUTES : PROJECTS_EVENT.drawnEnd - PROJECTS_EVENT.start)}
          projectColor={PROJECTS_COLOR}
          title={fullEventName}
          picker={eventPicker}
          hovered={cursorHovered}
        />
      {/if}
    {/if}

    <WelcomeCursor script={cursorScript} elapsed={realElapsed} width={canvasW} kind={mobileShell ? "touch" : "pointer"} bind:position={cursorPoint} />
  </div>
</div>

<style>
  /* The phone's resize knobs on an event being created, as the Calendar draws them. */
  .resize-knob {
    width: 2.75rem;
    height: 2.75rem;
    margin: -1.375rem -0.5rem;
  }

  .resize-knob::after {
    content: "";
    position: absolute;
    top: 50%;
    left: 50%;
    width: 0.875rem;
    height: 0.875rem;
    border-radius: 9999px;
    background-color: var(--cal-bg);
    border: 2px solid var(--knob-color);
    transform: translate(-50%, -50%);
  }

  /* The list's row dividers, as the List view draws them from the content start to just before the right edge. */
  .list-scroll .list-divider {
    position: relative;
  }

  .list-scroll .list-divider::after {
    position: absolute;
    right: 0.25rem;
    bottom: 0;
    left: var(--list-divider-left);
    height: 0;
    border-bottom: 1px solid var(--cal-gridline);
    content: "";
    pointer-events: none;
  }

  /* The project's playlists for each phase, as the Event defaults lay them out. */
  .phase-music {
    container-type: inline-size;
  }

  .phase-music-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 11rem;
    align-items: center;
    gap: 0.5rem 1rem;
    padding-inline: 0.25rem;
  }

  .phase-music-grid.with-sounds {
    grid-template-columns: minmax(0, 1fr) 11rem 11rem;
    column-gap: 0.5rem;
  }

  @container (width < 32rem) {
    .phase-music-grid.with-sounds {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .with-sounds .phase-music-label {
      grid-column: 1 / -1;
      margin-top: 0.25rem;
    }
  }

  @container (width < 20rem) {
    .phase-music-grid:not(.with-sounds) {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
