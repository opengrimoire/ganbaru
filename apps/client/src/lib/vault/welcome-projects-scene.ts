/**
 * Timing for the welcome scene on Projects, and the Novel project the welcome scenes on Projects and on tasks share. In
 * the Calendar, the options button opens the panel that lists every project, and Novel's settings button opens its event
 * defaults, where an event name is typed, a duration and a Pomodoro are picked, the group's music is turned off to pick a
 * playlist for each phase, and the defaults are saved and closed, scrolling each control that needs it into view before its tap. The options panel
 * then closes, an event is dragged out, and picking the Novel project in its panel gives it every default just set: its
 * name, color, length, Pomodoro, and playlists, and the event is saved.
 */

import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipes,
  WELCOME_CURSOR_REST_MS,
  welcomeSwipeDrags,
  welcomeWheelSpan,
  type WelcomeCursorClickOptions,
  type WelcomeCursorScript,
  type WelcomeCursorStop,
  type WelcomeCursorSpan,
  type WelcomeKeyboardStop,
  type WelcomeSwipeDrag,
  type WelcomeSwipeOptions,
  type WelcomeSwipeStop,
} from "./welcome-cursor";
import type { WelcomeEventPanelFrame } from "./welcome-event-panel";
import {
  easeInOutCubic,
  FILM_DEFAULT_PRESET,
  FILM_SHEET_RISE_MS,
  filmCaretOn,
  filmDayRails,
  filmSpan,
  filmTap,
  filmTyped,
  type FilmRail,
} from "./welcome-film";
import type { MusicScenePlaylist } from "./welcome-music-scene";
import {
  welcomeTimeline,
  welcomeTimelineBase,
  welcomeTimelineSwiped,
  type WelcomeScrollPlay,
  type WelcomeTimeline,
  type WelcomeTimelineScroll,
} from "./welcome-timeline";
import type { PomodoroPresetKey } from "$lib/pomodoro/rhythm";

/** The default task statuses, by their localized name's key, in the order a new project seeds them. */
export type ProjectsSceneStatus = "backlog" | "todo" | "inProgress" | "inReview" | "blocked" | "done";

/** The default task priorities, by their localized name's key, in the order a new project seeds them. */
export type ProjectsScenePriority = "urgent" | "high" | "normal" | "low";

/** The scene's tasks, by their localized title's key. */
export type ProjectsSceneTask =
  | "outlinePlot"
  | "writeOpening"
  | "buildCharacters"
  | "researchSetting"
  | "draftChapter"
  | "outlineScenes"
  | "firstDraft";

/** The Pomodoro phases a project picks a playlist for, in the order the settings list them. */
export type ProjectsScenePhase = "focus" | "short-break" | "long-break";

/** The pickers the scene opens in the event defaults. */
export type ProjectsScenePicker = "duration" | "pomodoro" | ProjectsScenePhase;

/** The pickers in the order the scene opens them, which is their order in the event defaults. */
export const PROJECTS_PICKERS: readonly ProjectsScenePicker[] = [
  "duration",
  "pomodoro",
  "focus",
  "short-break",
  "long-break",
];

/** The event defaults controls the scene taps below the event name: the pickers, and the switch that follows the group's music. */
export type ProjectsSettingsControl = ProjectsScenePicker | "group-music";

/** Those controls in the order the scene uses them, which is their order in the event defaults. */
export const PROJECTS_SETTINGS_CONTROLS: readonly ProjectsSettingsControl[] = [
  "duration",
  "pomodoro",
  "group-music",
  "focus",
  "short-break",
  "long-break",
];

/** One task in the Novel project's General section. Dates are days from the scene's day, or null when unset. */
export interface ProjectsSceneTaskEntry {
  key: ProjectsSceneTask;
  status: ProjectsSceneStatus;
  priority: ProjectsScenePriority;
  start: number | null;
  due: number | null;
}

/** The default statuses in the order a new project seeds them, as the status menu lists them. */
export const PROJECTS_STATUS_ORDER: readonly ProjectsSceneStatus[] = ["backlog", "todo", "inProgress", "inReview", "blocked", "done"];

/** The default priorities in the order a new project seeds them, as the priority menu lists them. */
export const PROJECTS_PRIORITY_ORDER: readonly ProjectsScenePriority[] = ["urgent", "high", "normal", "low"];

/** The palette slot of each default status, as a new project seeds them. */
export const PROJECTS_STATUS_COLORS: Readonly<Record<ProjectsSceneStatus, number>> = {
  backlog: 30,
  todo: 31,
  inProgress: 19,
  inReview: 23,
  blocked: 2,
  done: 13,
};

/** The palette slot of each default priority, as a new project seeds them. */
export const PROJECTS_PRIORITY_COLORS: Readonly<Record<ProjectsScenePriority, number>> = {
  urgent: 2,
  high: 7,
  normal: 19,
  low: 30,
};

/** The General section's tasks before the scene on tasks adds one, in list order. */
export const PROJECTS_TASKS: readonly ProjectsSceneTaskEntry[] = [
  { key: "outlinePlot", status: "done", priority: "normal", start: -10, due: -4 },
  { key: "writeOpening", status: "inProgress", priority: "high", start: -2, due: 2 },
  { key: "buildCharacters", status: "todo", priority: "normal", start: 1, due: 5 },
  { key: "researchSetting", status: "backlog", priority: "low", start: null, due: 9 },
];

/** The project's color, a palette slot, which its events take. */
export const PROJECTS_COLOR = 14;

/** The project's default duration once it is picked, in minutes. */
export const PROJECTS_DEFAULT_MINUTES = 120;

/** The project's Pomodoro preset once it is picked. */
export const PROJECTS_PRESET: PomodoroPresetKey = "creative";

/** The phases in the order the settings list their playlists. */
export const PROJECTS_PHASES: readonly ProjectsScenePhase[] = ["focus", "short-break", "long-break"];

/** The playlist picked for each phase. */
export const PROJECTS_PLAYLISTS: Readonly<Record<ProjectsScenePhase, MusicScenePlaylist>> = {
  focus: "workFocus",
  "short-break": "breakCalm",
  "long-break": "breakActive",
};

/** Moments of the scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const PROJECTS_BEATS = {
  /** A tap on the Calendar's options button opens the panel that lists every project. */
  optionsTap: 1500,
  /** A tap on Novel's settings button opens its event defaults, with the event name at their top. */
  settingsTap: 2700,
  /** A tap on the event name field focuses it, and the name is typed. */
  nameTap: 4000,
  nameTypeStart: 4740,
  nameTypeEnd: 5640,
  /**
   * Each picker is scrolled into view, opens with a tap, and a tap picks an option. Each scroll starts as a phone's
   * finger presses to swipe it and has settled on both platforms by its end.
   */
  durationScrollStart: 6390,
  durationScrollEnd: 7660,
  durationTap: 8360,
  durationPick: 9560,
  pomodoroScrollStart: 9960,
  pomodoroScrollEnd: 11230,
  pomodoroTap: 11930,
  pomodoroPick: 13130,
  /** The switch that follows the group's music is turned off, which lets the project pick its own playlists. */
  groupMusicScrollStart: 13530,
  groupMusicScrollEnd: 14800,
  groupMusicTap: 15500,
  focusScrollStart: 15900,
  focusScrollEnd: 17170,
  focusTap: 17870,
  focusPick: 19170,
  shortBreakScrollStart: 19570,
  shortBreakScrollEnd: 20840,
  shortBreakTap: 21540,
  shortBreakPick: 22740,
  longBreakScrollStart: 23140,
  longBreakScrollEnd: 24410,
  longBreakTap: 25110,
  longBreakPick: 26310,
  /** Save saves the defaults and turns back to its idle color, and the close button then returns to the options panel. */
  settingsSaveTap: 27610,
  settingsCloseTap: 29010,
  /** The options close with their close button. */
  optionsCloseTap: 30210,
  /** A press drags an event out over the empty hour, and letting go opens the event panel on it. */
  createStart: 31410,
  createEnd: 32110,
  panelOpen: 32260,
  /**
   * The project trigger, then the Personal group, which the desktop pointer rests on to open its projects, then Novel,
   * which gives the event the project's defaults.
   */
  projectTap: 33260,
  groupTap: 34360,
  projectPick: 35460,
  /** Once the event shows the project's defaults, Save saves the event and closes the panel. */
  eventSaveTap: 37260,
  end: 38660,
} as const;

const B = PROJECTS_BEATS;

/** How long the last frame rests before the scene starts over. */
export const PROJECTS_END_HOLD_MS = 900;

/** The frame shown as a still with reduced motion: the event with every project default, before Save. */
export const PROJECTS_STILL = B.projectPick + 1000;

/** The Calendar event, in minutes of the day: the length it is dragged out to, before the project's default replaces it. */
export const PROJECTS_EVENT = { start: 10 * 60, drawnEnd: 11 * 60 } as const;

/** The event's Focus rail before and after the project is picked, planned by the Calendar's own rhythm. */
export const PROJECTS_DEFAULT_RAIL: FilmRail = filmDayRails([
  { start: PROJECTS_EVENT.start, end: PROJECTS_EVENT.drawnEnd, preset: FILM_DEFAULT_PRESET },
])[0];
export const PROJECTS_RAIL: FilmRail = filmDayRails([
  { start: PROJECTS_EVENT.start, end: PROJECTS_EVENT.start + PROJECTS_DEFAULT_MINUTES, preset: PROJECTS_PRESET },
])[0];

/** The current time in the Calendar, in minutes of the day, shortly before the event. */
export const PROJECTS_CLOCK = PROJECTS_EVENT.start - 20;
/** How long a list cell or a picked option shows as hovered before its tap lands, as the pointer rests on it. */
export const PROJECTS_HOVER_LEAD_MS = 420;

/** A scroll of the settings that brings a control into view: the drags a phone's finger makes, and the desktop wheel's span. */
export interface ProjectsSettingsScroll {
  target: ProjectsSettingsControl;
  drags: readonly WelcomeSwipeDrag[];
  wheel: WelcomeCursorSpan;
}

/** One scroll of the settings, which a phone's finger drags once from `start` and the desktop wheel scrolls over `wheelMs`. */
function settingsScrollAt(target: ProjectsSettingsControl, start: number, wheelMs: number): ProjectsSettingsScroll {
  const drags = welcomeSwipeDrags(start, 1);
  return { target, drags, wheel: welcomeWheelSpan(drags, wheelMs) };
}

/** How long the desktop wheel takes to scroll the settings to the group music switch, past the idle settings, and to the other controls. */
const GROUP_MUSIC_WHEEL_MS = 500;
const CONTROL_WHEEL_MS = 400;

/** The scroll that brings each settings control into view, in the order the scene uses them. */
export const PROJECTS_SETTINGS_SCROLLS: readonly ProjectsSettingsScroll[] = [
  settingsScrollAt("duration", B.durationScrollStart, CONTROL_WHEEL_MS),
  settingsScrollAt("pomodoro", B.pomodoroScrollStart, CONTROL_WHEEL_MS),
  settingsScrollAt("group-music", B.groupMusicScrollStart, GROUP_MUSIC_WHEEL_MS),
  settingsScrollAt("focus", B.focusScrollStart, CONTROL_WHEEL_MS),
  settingsScrollAt("short-break", B.shortBreakScrollStart, CONTROL_WHEEL_MS),
  settingsScrollAt("long-break", B.longBreakScrollStart, CONTROL_WHEEL_MS),
];

/** The scrolls of the settings, each spanning its one drag in the beats, which a layout plays as it needs. */
export const PROJECTS_SETTINGS_TIMELINE_SCROLLS: readonly WelcomeTimelineScroll<ProjectsSettingsControl>[] = PROJECTS_SETTINGS_SCROLLS.map(
  ({ target, drags }) => ({ key: target, span: drags[0].press }),
);

/** The scene's timeline as its beats lay it out; see {@link projectsTimeline}. */
export const PROJECTS_TIMELINE: WelcomeTimeline<ProjectsSettingsControl> = welcomeTimeline(B.end, PROJECTS_SETTINGS_TIMELINE_SCROLLS);

/** The scene's timeline with each settings scroll played as `plays` says, as the scene's measured layout needs. */
export function projectsTimeline(
  plays: Partial<Record<ProjectsSettingsControl, WelcomeScrollPlay>>,
): WelcomeTimeline<ProjectsSettingsControl> {
  return welcomeTimeline(B.end, PROJECTS_SETTINGS_TIMELINE_SCROLLS, plays);
}

/** The tap that opens each picker and the tap that picks its option. */
const PICKER_TAPS: Readonly<Record<ProjectsScenePicker, { tap: number; pick: number }>> = {
  duration: { tap: B.durationTap, pick: B.durationPick },
  pomodoro: { tap: B.pomodoroTap, pick: B.pomodoroPick },
  focus: { tap: B.focusTap, pick: B.focusPick },
  "short-break": { tap: B.shortBreakTap, pick: B.shortBreakPick },
  "long-break": { tap: B.longBreakTap, pick: B.longBreakPick },
};

/** Whether the option about to be picked in `picker` shows as hovered, before its tap lands. */
export function projectsOptionHovered(elapsed: number, picker: ProjectsScenePicker): boolean {
  const { pick } = PICKER_TAPS[picker];
  return elapsed >= pick - PROJECTS_HOVER_LEAD_MS && elapsed < pick;
}

/** Whether Novel's event defaults are open: they open with the settings tap and close with the close button, both at once. */
export function projectsSettingsOpen(elapsed: number): boolean {
  return elapsed >= B.settingsTap && elapsed < B.settingsCloseTap;
}

/** Whether the Calendar's options are open, which highlights their button: from its tap until they close, behind the event defaults too. */
export function projectsOptionsOpen(elapsed: number): boolean {
  return elapsed >= B.optionsTap && elapsed < B.optionsCloseTap;
}

/**
 * Where the settings are scrolling: from the control the last scroll brought into view, or from the top when `from` is
 * null, to the control the current scroll brings into view, `progress` of the way from 0 to 1. Both are null before the
 * first scroll starts. The scene measures each control to turn this into pixels. With `touch`, a phone's finger drags
 * the settings, so they move only while the finger does; otherwise the desktop wheel scrolls them. `elapsed` is the time
 * `timeline` plays the scene at.
 */
export function projectsSettingsScroll(
  elapsed: number,
  touch = false,
  timeline: WelcomeTimeline<ProjectsSettingsControl> = PROJECTS_TIMELINE,
): {
  from: ProjectsSettingsControl | null;
  to: ProjectsSettingsControl | null;
  progress: number;
} {
  const base = welcomeTimelineBase(timeline, elapsed);
  const started = PROJECTS_SETTINGS_SCROLLS.filter((scroll) => base >= (scroll.drags[0]?.press.start ?? 0));
  const current = started.at(-1);
  if (!current) return { from: null, to: null, progress: 0 };
  return {
    from: started.at(-2)?.target ?? null,
    to: current.target,
    progress: touch
      ? welcomeTimelineSwiped(timeline, current.target, elapsed)
      : easeInOutCubic(filmSpan(base, current.wheel.start, current.wheel.end)),
  };
}

/**
 * The event defaults picker that is open, or null while all are closed. Each picker closes as its
 * option is picked.
 */
export function projectsSettingsPicker(elapsed: number): ProjectsScenePicker | null {
  for (const picker of Object.keys(PICKER_TAPS) as ProjectsScenePicker[]) {
    const { tap, pick } = PICKER_TAPS[picker];
    if (elapsed >= tap && elapsed < pick) return picker;
  }
  return null;
}

/** Whether the event name field has focus: from its tap until the tap on the duration moves on. */
export function projectsEventNameFocused(elapsed: number): boolean {
  return elapsed >= B.nameTap && elapsed < B.durationTap;
}

/** As much of `name` as has been typed into the event name field. */
export function projectsEventName(elapsed: number, name: string): string {
  return filmTyped(elapsed, name, B.nameTypeStart, B.nameTypeEnd);
}

/** Whether the event name field's caret shows: steady while typing, then blinking while the field has focus. */
export function projectsEventNameCaretOn(elapsed: number): boolean {
  return projectsEventNameFocused(elapsed) && filmCaretOn(elapsed, B.nameTypeEnd);
}

/** The project's default duration in minutes, or null before one is picked. */
export function projectsDefaultMinutes(elapsed: number): number | null {
  return elapsed >= B.durationPick ? PROJECTS_DEFAULT_MINUTES : null;
}

/** The project's Pomodoro preset, or null before one is picked. */
export function projectsDefaultPreset(elapsed: number): PomodoroPresetKey | null {
  return elapsed >= B.pomodoroPick ? PROJECTS_PRESET : null;
}

/** Whether the project follows its group's music, as a new project in a group does, until its switch is turned off. */
export function projectsGroupMusicFollowed(elapsed: number): boolean {
  return elapsed < B.groupMusicTap;
}

/** How long a switch's thumb takes to slide across. */
const SWITCH_SLIDE_MS = 150;

/** How far across the group music switch's thumb is, from 1 while on to 0 while off, easing once it is tapped. */
export function projectsGroupMusicThumb(elapsed: number): number {
  return 1 - easeInOutCubic(filmSpan(elapsed, B.groupMusicTap, B.groupMusicTap + SWITCH_SLIDE_MS));
}

/** The project's playlist for `phase`, or null before one is picked. */
export function projectsPlaylist(elapsed: number, phase: ProjectsScenePhase): MusicScenePlaylist | null {
  return elapsed >= PICKER_TAPS[phase].pick ? PROJECTS_PLAYLISTS[phase] : null;
}

/** Whether the settings have unsaved changes, so Save shows as the primary action. */
export function projectsSettingsDirty(elapsed: number): boolean {
  return elapsed >= B.nameTypeStart && elapsed < B.settingsSaveTap;
}

/** Whether the event is on the day: from the press that starts drawing it. */
export function projectsEventDrawnIn(elapsed: number): boolean {
  return elapsed >= B.createStart;
}

/** How far the event has been dragged out to its drawn length, from 0 to 1, easing as the press moves. */
export function projectsEventDrawn(elapsed: number): number {
  return easeInOutCubic(filmSpan(elapsed, B.createStart, B.createEnd));
}

/** Whether the event is still being created: from the press that draws it until Save. */
export function projectsEventCreating(elapsed: number): boolean {
  return elapsed >= B.createStart && elapsed < B.eventSaveTap;
}

/** Whether the event panel is open: from letting go of the drawn event until Save is tapped. */
export function projectsPanelOpen(elapsed: number): boolean {
  return elapsed >= B.panelOpen && elapsed < B.eventSaveTap;
}

/** Whether the event has the Novel project, and with it every default the settings saved. */
export function projectsEventPicked(elapsed: number): boolean {
  return elapsed >= B.projectPick;
}

/**
 * The event's length in minutes: it grows with the press up to its drawn length, then takes the project's default
 * duration at once when the project is picked, as the Calendar applies it.
 */
export function projectsEventMinutes(elapsed: number): number {
  if (projectsEventPicked(elapsed)) return PROJECTS_DEFAULT_MINUTES;
  return (PROJECTS_EVENT.drawnEnd - PROJECTS_EVENT.start) * projectsEventDrawn(elapsed);
}

/**
 * The event's rail at this moment: none while it is still being drawn, then its default rhythm once the panel opens on
 * it, then the project's once the project is picked.
 */
export function projectsEventRail(elapsed: number): FilmRail | null {
  if (elapsed < B.panelOpen) return null;
  return projectsEventPicked(elapsed) ? PROJECTS_RAIL : PROJECTS_DEFAULT_RAIL;
}

/** The project picker's open pane: the groups after the project trigger is tapped, then the group's projects. */
function projectPane(elapsed: number): "groups" | "projects" | null {
  if (elapsed >= B.groupTap && elapsed < B.projectPick) return "projects";
  if (elapsed >= B.projectTap && elapsed < B.groupTap) return "groups";
  return null;
}

/**
 * The event panel at `elapsed`, with the project's event name, which fills the empty title as the project is picked,
 * and `playlist`'s icon and localized name for each phase's project playlist.
 */
export function projectsEventPanelFrame(
  elapsed: number,
  eventName: string,
  playlist: (key: MusicScenePlaylist) => { icon: string; name: string },
): WelcomeEventPanelFrame {
  const picked = projectsEventPicked(elapsed);
  return {
    sheetRise: 1 - (1 - filmSpan(elapsed, B.panelOpen, B.panelOpen + FILM_SHEET_RISE_MS)) ** 3,
    sheetExpand: 0,
    pane: projectPane(elapsed),
    picked,
    typed: picked ? eventName : "",
    typing: false,
    caretOn: false,
    touches: {
      project: filmTap(elapsed, B.projectTap),
      projectPick: filmTap(elapsed, B.projectPick),
      title: 0,
      sheetDrag: 0,
      music: 0,
      save: filmTap(elapsed, B.eventSaveTap),
    },
    preset: picked ? PROJECTS_PRESET : FILM_DEFAULT_PRESET,
    music: {
      enabled: picked,
      expanded: 0,
      rows: PROJECTS_PHASES.map((phase) => {
        const { icon, name } = playlist(PROJECTS_PLAYLISTS[phase]);
        return { phase, playlistIcon: icon, playlistName: name, chosen: picked, touch: 0 };
      }),
      picker: null,
    },
    scroll: 0,
  };
}

/** How long before the drag starts the press that draws the event comes down, for a finger or the mouse button. */
export const PROJECTS_CREATE_PRESS_MS = 140;

/**
 * The `data-cursor` names of the list's and the settings' content, which move as they scroll, for the phone's finger that
 * swipes them.
 */
export const PROJECTS_LIST_CONTENT_TARGET = "projects-list-content";
export const PROJECTS_SETTINGS_CONTENT_TARGET = "projects-settings-content";

/** Where the pointer rests on the list as the welcome scene on tasks starts. */
export const PROJECTS_CURSOR_REST_ANCHOR = [0.6, 0.3] as const;

/** The phone finger's way down to the keyboard once it taps into the event name, while the name is typed. */
const NAME_KEYBOARD = cursorKeyboard(B.nameTap, B.nameTypeEnd);

/**
 * How the desktop pointer reaches a picker's control once the wheel brings it into view: it leaves this long before
 * the scroll ends, chasing the control as it settles, and travels slower than a default move, as the control is further
 * from the option it last picked than that option was from its own control.
 */
const PROJECTS_PICKER_CHASE_MS = 600;
const PROJECTS_PICKER_REACH = { travel: 820, rest: 180 } as const satisfies Pick<WelcomeCursorClickOptions, "travel" | "rest">;

/** How long the pointer travels from the last option it picks down to Save, a long way across the panel. */
const PROJECTS_SAVE_TRAVEL_MS = 700;

/** Where on the settings a phone's finger presses to swipe them: low, so the settings it drags up stay under it. */
export const PROJECTS_SETTINGS_SWIPE_ANCHOR: readonly [number, number] = [0.6, 0.75];

/** The settings' scroll that brings `target` into view. */
function settingsScroll(target: ProjectsSettingsControl): ProjectsSettingsScroll {
  const scroll = PROJECTS_SETTINGS_SCROLLS.find((entry) => entry.target === target);
  if (!scroll) throw new Error(`No settings scroll brings ${target} into view`);
  return scroll;
}

/** A phone finger's drags of the settings up through the scroll that brings `target` into view, leaving for the first as `wait` allows. */
function settingsSwipe(target: ProjectsSettingsControl, wait: Pick<WelcomeSwipeOptions, "after" | "minTravel">): WelcomeSwipeStop[] {
  return cursorSwipes("projects-settings-scroll", PROJECTS_SETTINGS_CONTENT_TARGET, settingsScroll(target).drags, {
    anchor: PROJECTS_SETTINGS_SWIPE_ANCHOR,
    ...wait,
  });
}

/** The tap that uses each control, and the last tap on it, which picks the option for a picker. */
function controlTaps(control: ProjectsSettingsControl): { tap: number; last: number } {
  if (control === "group-music") return { tap: B.groupMusicTap, last: B.groupMusicTap };
  const { tap, pick } = PICKER_TAPS[control];
  return { tap, last: pick };
}

/**
 * The pointer using `control` once its scroll brings it into view: opening a picker and picking its option, or turning
 * the switch. A phone's finger, given `touch`, drags the settings up to the control first, once it is done with the
 * previous control or, when it comes back up from `touch.keyboard`, once the typing there has finished, and taps the
 * control once it has lifted.
 */
function controlClicks(control: ProjectsSettingsControl, touch?: { keyboard?: WelcomeKeyboardStop }): WelcomeCursorStop[] {
  const { tap, last } = controlTaps(control);
  const clicks = (after: number, reach: Pick<WelcomeCursorClickOptions, "travel" | "rest"> = {}) => [
    cursorClick(`projects-${control}`, tap, { after, ...reach }),
    ...(last > tap ? [cursorClick(`projects-${control}-option`, last)] : []),
  ];
  if (!touch) return clicks(settingsScroll(control).wheel.end - PROJECTS_PICKER_CHASE_MS, PROJECTS_PICKER_REACH);
  const previous = PROJECTS_SETTINGS_CONTROLS[PROJECTS_SETTINGS_CONTROLS.indexOf(control) - 1];
  const swipe = settingsSwipe(control, touch.keyboard ? cursorRise(touch.keyboard) : { after: previous ? controlTaps(previous).last : undefined });
  return [...swipe, ...clicks(swipe.at(-1)?.press.end ?? settingsScroll(control).wheel.end)];
}

/**
 * The pointer opening the Calendar's options and Novel's event defaults from them, clicking into the event name, using
 * each control below it, then saving and closing the defaults and closing the options. A phone's finger,
 * given its `keyboard`, drags the settings up to each control instead of resting while they scroll, and drops out of
 * view to the keyboard once it taps into the event name, while the name is typed, coming back up for the duration once
 * the typing has finished.
 */
function settingsStops(keyboard?: WelcomeKeyboardStop): WelcomeCursorStop[] {
  return [
    // It starts in the toolbar's empty space, off its buttons, so it visibly moves over to the options button.
    cursorRest("calendar-toolbar-space", 0, { anchor: [0.5, 0.5] }),
    cursorClick("calendar-options", B.optionsTap, { after: 0 }),
    cursorClick("projects-settings", B.settingsTap, { after: B.optionsTap }),
    cursorClick("projects-name", B.nameTap, { glyph: "text", after: B.settingsTap, stays: true }),
    ...(keyboard ? [keyboard] : []),
    ...PROJECTS_SETTINGS_CONTROLS.flatMap((control, index) =>
      controlClicks(control, keyboard ? { keyboard: index === 0 ? keyboard : undefined } : undefined),
    ),
    cursorClick("projects-save", B.settingsSaveTap, { after: B.longBreakPick, travel: PROJECTS_SAVE_TRAVEL_MS }),
    cursorClick("projects-close", B.settingsCloseTap),
    cursorClick("calendar-options-close", B.optionsCloseTap, { after: B.settingsCloseTap }),
  ];
}

/** The settings for the desktop pointer and for the phone's touch. */
const SETTINGS_STOPS = settingsStops();
const SETTINGS_TOUCH_STOPS = settingsStops(NAME_KEYBOARD);

/** The pointer pressing on the empty hour once the options close, and dragging the event out until it lets go. */
const CREATE_STOPS: readonly WelcomeCursorStop[] = [
  {
    target: "projects-drag",
    anchor: [0.6, 1],
    depart: B.optionsCloseTap,
    arrive: B.createStart - PROJECTS_CREATE_PRESS_MS - WELCOME_CURSOR_REST_MS,
  },
  {
    target: "projects-drag",
    anchor: [0.6, 1],
    depart: B.createStart,
    arrive: B.createEnd,
    press: { start: B.createStart - PROJECTS_CREATE_PRESS_MS, end: B.createEnd },
    follow: true,
  },
];

/**
 * The desktop pointer's path through the scene: it goes through the event defaults from the Calendar's options,
 * drags the event out, picks Novel in its panel, hovering Personal to show its projects as the desktop picker
 * does, and saves it.
 */
export const PROJECTS_CURSOR: WelcomeCursorScript = [
  ...SETTINGS_STOPS,
  ...CREATE_STOPS,
  cursorClick("panel-project", B.projectTap, { after: B.panelOpen }),
  cursorRest("panel-group", B.groupTap),
  cursorClick("panel-project-pick", B.projectPick),
  cursorClick("panel-save", B.eventSaveTap),
];

/**
 * The phone's touch, which moves, rests, and presses as the desktop pointer does: it goes through the event
 * defaults, out of view at the keyboard while the event name is typed, closes the options, drags the event out, and
 * once the event sheet has risen taps the project trigger and Novel in the picker's one list, and saves the event from the
 * sheet at its peek.
 */
export const PROJECTS_TOUCH: WelcomeCursorScript = [
  ...SETTINGS_TOUCH_STOPS,
  ...CREATE_STOPS,
  cursorClick("panel-project", B.projectTap, { after: B.panelOpen + FILM_SHEET_RISE_MS }),
  cursorClick("panel-project-pick", B.projectPick, { after: B.projectTap, anchor: [0.4, 0.5] }),
  cursorClick("panel-save", B.eventSaveTap),
];
