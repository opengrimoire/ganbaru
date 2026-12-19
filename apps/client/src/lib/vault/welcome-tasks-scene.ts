/**
 * Timing for the welcome scene on tasks. In the Novel project's List view, a task is typed into the add row at the
 * bottom of the list and added, its row is expanded and two subtasks are typed into its add-subtask row, and then the
 * task's status, its first subtask's status, and the task's priority are changed from their cells in the table.
 */

import {
  cursorClick,
  cursorKeyboard,
  cursorRest,
  cursorRise,
  cursorSwipes,
  WELCOME_CURSOR_SCROLL_OVERLAP_MS,
  welcomeSwipeDrags,
  welcomeWheelSpan,
  type WelcomeCursorScript,
  type WelcomeCursorStop,
  type WelcomeCursorSpan,
  type WelcomeKeyboardStop,
  type WelcomeSwipeDrag,
  type WelcomeSwipeOptions,
  type WelcomeSwipeStop,
} from "./welcome-cursor";
import { easeInOutCubic, filmCaretOn, filmSpan, filmTap, filmTyped } from "./welcome-film";
import {
  PROJECTS_CURSOR_REST_ANCHOR,
  PROJECTS_HOVER_LEAD_MS,
  PROJECTS_LIST_CONTENT_TARGET,
  type ProjectsScenePriority,
  type ProjectsSceneStatus,
  type ProjectsSceneTaskEntry,
} from "./welcome-projects-scene";
import {
  welcomeTimeline,
  welcomeTimelineBase,
  welcomeTimelineSwiped,
  type WelcomeScrollPlay,
  type WelcomeTimeline,
  type WelcomeTimelineScroll,
} from "./welcome-timeline";

/** The cell menus the scene opens in the list: the added task's status and priority, and its first subtask's status. */
export type TasksSceneCell = "status" | "subtaskStatus" | "priority";

/** The `data-cursor` name of each cell the scene opens. */
export const TASKS_CELL_TARGETS: Readonly<Record<TasksSceneCell, string>> = {
  status: "tasks-status",
  subtaskStatus: "tasks-subtask-status",
  priority: "tasks-priority",
};

/** The task the scene adds, as a new task starts: the default status and priority, with no dates. */
export const TASKS_NEW_TASK: ProjectsSceneTaskEntry = { key: "draftChapter", status: "todo", priority: "normal", start: null, due: null };

/** The subtasks the scene adds under the new task, in the order they are typed, each as a new subtask starts. */
export const TASKS_SUBTASKS: readonly ProjectsSceneTaskEntry[] = [
  { key: "outlineScenes", status: "todo", priority: "normal", start: null, due: null },
  { key: "firstDraft", status: "todo", priority: "normal", start: null, due: null },
];

/** The status and priority the added task is given from its cells; its first subtask is given the same status. */
export const TASKS_NEW_STATUS: ProjectsSceneStatus = "inProgress";
export const TASKS_NEW_PRIORITY: ProjectsScenePriority = "high";

/** Moments of the scene, in milliseconds from its start. A tap's beat is the moment it lands. */
export const TASKS_BEATS = {
  /** A tap on the add row opens its field, a title is typed, and Enter adds the task, keeping the field open. */
  addTap: 800,
  taskTypeStart: 1540,
  taskTypeEnd: 2340,
  taskSubmit: 2740,
  /** A tap on the new task's chevron closes the add field and expands the task, showing its add-subtask row. */
  expandTap: 3740,
  /** A tap on the add-subtask row opens its field, and two subtasks are typed and added with Enter, one after the other. */
  subtaskAddTap: 4440,
  firstSubtaskTypeStart: 5180,
  firstSubtaskTypeEnd: 5980,
  firstSubtaskSubmit: 6380,
  secondSubtaskTypeStart: 6580,
  secondSubtaskTypeEnd: 7380,
  secondSubtaskSubmit: 7780,
  /**
   * The list scrolls the new task's status into view, a tap opens its menu and closes the subtask field, and In progress
   * is picked. Each scroll starts as a phone's finger presses to swipe it and has settled on both platforms by its end.
   */
  statusScrollStart: 8430,
  statusScrollEnd: 9700,
  statusTap: 10400,
  statusPick: 11700,
  /** A tap on the first subtask's status, in the same column, opens its menu, and In progress is picked. */
  subtaskStatusTap: 12600,
  subtaskStatusPick: 13900,
  /** The list scrolls on to the task's priority, a tap opens its menu, and High is picked. */
  priorityScrollStart: 14400,
  priorityScrollEnd: 15670,
  priorityTap: 16370,
  priorityPick: 17670,
  end: 18970,
} as const;

const B = TASKS_BEATS;

/** How long the last frame rests before the scene starts over. */
export const TASKS_END_HOLD_MS = 900;

/** The frame shown as a still with reduced motion: the added task and its subtasks, with their new statuses and the task's new priority. */
export const TASKS_STILL = B.end;

/** How long the desktop wheel takes to scroll the list on to each cell. */
const LIST_WHEEL_MS = 500;

/**
 * The list's sideways scrolls a person makes, on to the added task's status and then on to its priority: a phone's
 * finger drags it once for each, and the desktop wheel scrolls it as the finger's drag would start moving it.
 */
export const TASKS_STATUS_DRAGS: readonly WelcomeSwipeDrag[] = welcomeSwipeDrags(B.statusScrollStart, 1);
export const TASKS_PRIORITY_DRAGS: readonly WelcomeSwipeDrag[] = welcomeSwipeDrags(B.priorityScrollStart, 1);
export const TASKS_STATUS_WHEEL: WelcomeCursorSpan = welcomeWheelSpan(TASKS_STATUS_DRAGS, LIST_WHEEL_MS);
export const TASKS_PRIORITY_WHEEL: WelcomeCursorSpan = welcomeWheelSpan(TASKS_PRIORITY_DRAGS, LIST_WHEEL_MS);

/** The list's scrolls: on to the added task's status, and on to its priority. */
export type TasksScrollKey = "status" | "priority";

/** The scene's scrolls in order, each spanning its one drag in the beats, which a layout plays as it needs. */
export const TASKS_SCROLLS: readonly WelcomeTimelineScroll<TasksScrollKey>[] = [
  { key: "status", span: TASKS_STATUS_DRAGS[0].press },
  { key: "priority", span: TASKS_PRIORITY_DRAGS[0].press },
];

/** The scene's timeline as its beats lay it out; see {@link tasksTimeline}. */
export const TASKS_TIMELINE: WelcomeTimeline<TasksScrollKey> = welcomeTimeline(B.end, TASKS_SCROLLS);

/** The scene's timeline with each scroll played as `plays` says, as the scene's measured layout needs. */
export function tasksTimeline(plays: Partial<Record<TasksScrollKey, WelcomeScrollPlay>>): WelcomeTimeline<TasksScrollKey> {
  return welcomeTimeline(B.end, TASKS_SCROLLS, plays);
}

/** The tap that opens each cell menu and the tap that picks its option. */
const CELL_TAPS: Readonly<Record<TasksSceneCell, { tap: number; pick: number }>> = {
  status: { tap: B.statusTap, pick: B.statusPick },
  subtaskStatus: { tap: B.subtaskStatusTap, pick: B.subtaskStatusPick },
  priority: { tap: B.priorityTap, pick: B.priorityPick },
};

const CELLS = ["status", "subtaskStatus", "priority"] as const satisfies readonly TasksSceneCell[];

/** When each subtask is typed and added, in the order of {@link TASKS_SUBTASKS}. */
const SUBTASK_TYPING = [
  { start: B.firstSubtaskTypeStart, end: B.firstSubtaskTypeEnd, submit: B.firstSubtaskSubmit },
  { start: B.secondSubtaskTypeStart, end: B.secondSubtaskTypeEnd, submit: B.secondSubtaskSubmit },
] as const;

/** Whether the add row's field is open: from its tap until the tap on the new task's chevron closes it. */
export function tasksAddActive(elapsed: number): boolean {
  return elapsed >= B.addTap && elapsed < B.expandTap;
}

/** As much of `title` as the add row's field holds: typed a character at a time, and cleared once the task is added. */
export function tasksDraft(elapsed: number, title: string): string {
  return elapsed >= B.taskSubmit ? "" : filmTyped(elapsed, title, B.taskTypeStart, B.taskTypeEnd);
}

/** Whether the add row's caret shows: steady while typing, then blinking while its field stays open. */
export function tasksCaretOn(elapsed: number): boolean {
  return tasksAddActive(elapsed) && filmCaretOn(elapsed, B.taskTypeEnd);
}

/** Whether the typed task has been added to the list. */
export function tasksAdded(elapsed: number): boolean {
  return elapsed >= B.taskSubmit;
}

/** Whether the new task is expanded, showing its subtasks and its add-subtask row. */
export function tasksExpanded(elapsed: number): boolean {
  return elapsed >= B.expandTap;
}

/** How long the expand chevron takes to turn, as its `transition-transform` runs at the default duration. */
export const TASKS_CHEVRON_TURN_MS = 150;

/** How far the new task's chevron has turned toward pointing down, from 0 to 1, from the tap that expands the task. */
export function tasksChevronTurn(elapsed: number): number {
  return easeInOutCubic(filmSpan(elapsed, B.expandTap, B.expandTap + TASKS_CHEVRON_TURN_MS));
}

/** Whether the add-subtask row's field is open: from its tap until the tap on the new task's status closes it. */
export function tasksSubtaskAddActive(elapsed: number): boolean {
  return elapsed >= B.subtaskAddTap && elapsed < B.statusTap;
}

/** How many of {@link TASKS_SUBTASKS} have been added under the new task. */
export function tasksSubtaskCount(elapsed: number): number {
  return SUBTASK_TYPING.filter((typing) => elapsed >= typing.submit).length;
}

/**
 * As much of the subtask being typed as the add-subtask row's field holds, where `titles` are the subtasks' titles in
 * order: each typed a character at a time, and cleared once it is added.
 */
export function tasksSubtaskDraft(elapsed: number, titles: readonly string[]): string {
  const index = tasksSubtaskCount(elapsed);
  const typing = SUBTASK_TYPING[index];
  const title = titles[index];
  return typing && title !== undefined ? filmTyped(elapsed, title, typing.start, typing.end) : "";
}

/** Whether the add-subtask row's caret shows: steady while each subtask is typed, then blinking while its field stays open. */
export function tasksSubtaskCaretOn(elapsed: number): boolean {
  const typing = elapsed < B.secondSubtaskTypeStart ? SUBTASK_TYPING[0] : SUBTASK_TYPING[1];
  return tasksSubtaskAddActive(elapsed) && filmCaretOn(elapsed, typing.end);
}

/** The added task's status. */
export function tasksNewStatus(elapsed: number): ProjectsSceneStatus {
  return elapsed >= B.statusPick ? TASKS_NEW_STATUS : TASKS_NEW_TASK.status;
}

/** The status of the subtask at `index` in {@link TASKS_SUBTASKS}: the first one's changes from its cell. */
export function tasksSubtaskStatus(elapsed: number, index: number): ProjectsSceneStatus {
  const start = TASKS_SUBTASKS[index]?.status ?? TASKS_NEW_TASK.status;
  return index === 0 && elapsed >= B.subtaskStatusPick ? TASKS_NEW_STATUS : start;
}

/** The added task's priority. */
export function tasksNewPriority(elapsed: number): ProjectsScenePriority {
  return elapsed >= B.priorityPick ? TASKS_NEW_PRIORITY : TASKS_NEW_TASK.priority;
}

/**
 * How far the list has scrolled sideways, each from 0 to 1: `status` until the added task's status cell is in view,
 * then `priority` on until its priority cell is. With `touch`, a phone's finger drags it, so it moves only while the
 * finger does; otherwise the desktop wheel scrolls it. `elapsed` is the time `timeline` plays the scene at.
 */
export function tasksListScroll(
  elapsed: number,
  touch = false,
  timeline: WelcomeTimeline = TASKS_TIMELINE,
): { status: number; priority: number } {
  if (touch) return { status: welcomeTimelineSwiped(timeline, "status", elapsed), priority: welcomeTimelineSwiped(timeline, "priority", elapsed) };
  const base = welcomeTimelineBase(timeline, elapsed);
  return {
    status: easeInOutCubic(filmSpan(base, TASKS_STATUS_WHEEL.start, TASKS_STATUS_WHEEL.end)),
    priority: easeInOutCubic(filmSpan(base, TASKS_PRIORITY_WHEEL.start, TASKS_PRIORITY_WHEEL.end)),
  };
}

/** The cell menu that is open, or null while every one is closed. */
export function tasksCellMenu(elapsed: number): TasksSceneCell | null {
  for (const cell of CELLS) {
    if (elapsed >= CELL_TAPS[cell].tap && elapsed < CELL_TAPS[cell].pick) return cell;
  }
  return null;
}

/** Whether `cell` is highlighted: as the pointer rests on it before its tap, and while its menu is open. */
export function tasksCellHighlighted(elapsed: number, cell: TasksSceneCell): boolean {
  return elapsed >= CELL_TAPS[cell].tap - PROJECTS_HOVER_LEAD_MS && elapsed < CELL_TAPS[cell].pick;
}

/** Whether the option about to be picked in `cell`'s open menu shows as hovered, before its tap lands. */
export function tasksOptionHovered(elapsed: number, cell: TasksSceneCell): boolean {
  const { pick } = CELL_TAPS[cell];
  return elapsed >= pick - PROJECTS_HOVER_LEAD_MS && elapsed < pick;
}

/** The scene's touches, each from 0 to 1 as it shows. */
export interface TasksSceneTouches {
  add: number;
  expand: number;
  subtaskAdd: number;
  status: number;
  statusOption: number;
  subtaskStatus: number;
  subtaskStatusOption: number;
  priority: number;
  priorityOption: number;
}

/** The scene's touches at `elapsed`. */
export function tasksTouches(elapsed: number): TasksSceneTouches {
  return {
    add: filmTap(elapsed, B.addTap),
    expand: filmTap(elapsed, B.expandTap),
    subtaskAdd: filmTap(elapsed, B.subtaskAddTap),
    status: filmTap(elapsed, B.statusTap),
    statusOption: filmTap(elapsed, B.statusPick),
    subtaskStatus: filmTap(elapsed, B.subtaskStatusTap),
    subtaskStatusOption: filmTap(elapsed, B.subtaskStatusPick),
    priority: filmTap(elapsed, B.priorityTap),
    priorityOption: filmTap(elapsed, B.priorityPick),
  };
}

/**
 * Where on the list a phone's finger presses to swipe it sideways: near its right edge, over its rows, so it drags left
 * a long way.
 */
export const TASKS_LIST_SWIPE_ANCHOR: readonly [number, number] = [0.85, 0.35];

/** A phone finger's drags of the list sideways, leaving for the first as `wait` allows. */
function listSwipe(drags: readonly WelcomeSwipeDrag[], wait: Pick<WelcomeSwipeOptions, "after" | "minTravel">): WelcomeSwipeStop[] {
  return cursorSwipes("projects-list", PROJECTS_LIST_CONTENT_TARGET, drags, { anchor: TASKS_LIST_SWIPE_ANCHOR, ...wait });
}

/**
 * The cells' menus and options, the same for the pointer and the touch. The desktop pointer opens each cell as the list
 * scrolls it into view under the wheel. A phone's finger drags the list sideways to each cell first, the first time
 * as it comes back up from `keyboard` once the typing there has finished, and opens the cell once it has lifted.
 */
function cellStops(keyboard?: WelcomeKeyboardStop): WelcomeCursorStop[] {
  const statusSwipe = keyboard ? listSwipe(TASKS_STATUS_DRAGS, cursorRise(keyboard)) : [];
  const prioritySwipe = keyboard ? listSwipe(TASKS_PRIORITY_DRAGS, { after: B.subtaskStatusPick }) : [];
  const scrolled = (swipe: readonly WelcomeSwipeStop[], wheel: WelcomeCursorSpan) => ({
    after: swipe.at(-1)?.press.end ?? wheel.end - WELCOME_CURSOR_SCROLL_OVERLAP_MS,
  });
  return [
    ...statusSwipe,
    cursorClick(TASKS_CELL_TARGETS.status, B.statusTap, { glyph: "pointer", ...scrolled(statusSwipe, TASKS_STATUS_WHEEL) }),
    cursorClick("tasks-status-option", B.statusPick),
    cursorClick(TASKS_CELL_TARGETS.subtaskStatus, B.subtaskStatusTap, { glyph: "pointer", after: B.statusPick }),
    cursorClick("tasks-status-option", B.subtaskStatusPick, keyboard ? {} : { busy: [TASKS_PRIORITY_WHEEL] }),
    ...prioritySwipe,
    cursorClick(TASKS_CELL_TARGETS.priority, B.priorityTap, { glyph: "pointer", ...scrolled(prioritySwipe, TASKS_PRIORITY_WHEEL) }),
    // The picked priority's name is short, so the pointer lands on it rather than in the empty middle of the row.
    cursorClick("tasks-priority-option", B.priorityPick, { anchor: [0.3, 0.5] }),
  ];
}

/**
 * The desktop pointer's path through the scene: it clicks into the add row and stays there while the task is typed,
 * expands the new task once it is added and clicks into its add-subtask row while the subtasks are typed, then opens
 * each cell's menu once the list has scrolled to it and picks its option. Both status menus are the same menu, so their
 * option is one place.
 */
export const TASKS_CURSOR: WelcomeCursorScript = [
  cursorRest("projects-list", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  cursorClick("tasks-add", B.addTap, { glyph: "text", after: 0, stays: true }),
  cursorClick("tasks-expand", B.expandTap, { glyph: "pointer", after: B.taskSubmit }),
  cursorClick("tasks-subtask-add", B.subtaskAddTap, {
    glyph: "text",
    after: B.expandTap,
    busy: [TASKS_STATUS_WHEEL],
    stays: true,
  }),
  ...cellStops(),
];

/** How long the desktop pointer waits after the step before a scroll, the last Enter or pick, before its wheel turns. */
const TASKS_WHEEL_LEAD_MS = 300;

/** The stretches of the beats the desktop leaves out around each wheel scroll. */
type TasksDesktopCutKey = "statusLead" | "statusTail" | "priorityLead" | "priorityTail";

/** When the desktop pointer leaves for `target`, in the beats. */
function desktopDeparture(target: string): number {
  const stop = TASKS_CURSOR.find((entry) => entry.target === target);
  if (!stop) throw new Error(`The tasks scene's pointer never reaches ${target}`);
  return stop.depart;
}

/**
 * The time a phone needs around each scroll that a desktop does not: its finger rises from the keyboard to the list,
 * drags it for longer than the wheel turns, and lifts. The desktop leaves that time out, so its wheel turns shortly
 * after the step before it and its pointer leaves for the cell as soon as the wheel stops.
 */
const TASKS_DESKTOP_CUTS: readonly WelcomeTimelineScroll<TasksDesktopCutKey>[] = [
  { key: "statusLead", span: { start: B.secondSubtaskSubmit + TASKS_WHEEL_LEAD_MS, end: TASKS_STATUS_WHEEL.start } },
  { key: "statusTail", span: { start: TASKS_STATUS_WHEEL.end, end: desktopDeparture(TASKS_CELL_TARGETS.status) } },
  { key: "priorityLead", span: { start: B.subtaskStatusPick + TASKS_WHEEL_LEAD_MS, end: TASKS_PRIORITY_WHEEL.start } },
  { key: "priorityTail", span: { start: TASKS_PRIORITY_WHEEL.end, end: desktopDeparture(TASKS_CELL_TARGETS.priority) } },
];

const SKIPPED: WelcomeScrollPlay = { kind: "skip" };

/** The scene's timeline on a desktop, which leaves out the stretches of {@link TASKS_DESKTOP_CUTS}. */
export const TASKS_DESKTOP_TIMELINE: WelcomeTimeline<TasksDesktopCutKey> = welcomeTimeline(
  B.end,
  TASKS_DESKTOP_CUTS,
  { statusLead: SKIPPED, statusTail: SKIPPED, priorityLead: SKIPPED, priorityTail: SKIPPED },
);

/**
 * The phone finger's ways down to the keyboard: once it taps the add row, while the task is typed and added with Enter,
 * and once it taps the add-subtask row, while both subtasks are typed and added.
 */
const TASK_KEYBOARD = cursorKeyboard(B.addTap, B.taskSubmit);
const SUBTASKS_KEYBOARD = cursorKeyboard(B.subtaskAddTap, B.secondSubtaskSubmit);

/**
 * The phone's touch through the scene, on the pointer's path: it drops out of view to the keyboard after each tap into
 * a field while its text is typed, and comes back up once the typing has finished to drag the list sideways to each
 * cell before it opens it.
 */
export const TASKS_TOUCH: WelcomeCursorScript = [
  cursorRest("projects-list", 0, { anchor: PROJECTS_CURSOR_REST_ANCHOR }),
  cursorClick("tasks-add", B.addTap, { after: 0 }),
  TASK_KEYBOARD,
  cursorClick("tasks-expand", B.expandTap, cursorRise(TASK_KEYBOARD)),
  cursorClick("tasks-subtask-add", B.subtaskAddTap, { after: B.expandTap }),
  SUBTASKS_KEYBOARD,
  ...cellStops(SUBTASKS_KEYBOARD),
];
