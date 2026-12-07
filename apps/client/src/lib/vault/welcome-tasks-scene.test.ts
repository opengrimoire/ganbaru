import { describe, expect, it } from "vitest";
import { expectPressesOnTaps, expectScrollFollowsDrags, expectTouchLeavesForTyping } from "./welcome-cursor.test-helpers";
import { welcomeCursorFrame, welcomeCursorHovered, welcomeCursorScriptOrdered, welcomeSwipeLength } from "./welcome-cursor";
import { FILM_TAP_MS } from "./welcome-film";
import { welcomeTimelineReal, welcomeTimelineScript } from "./welcome-timeline";
import { PROJECTS_LIST_CONTENT_TARGET, PROJECTS_PRIORITY_ORDER, PROJECTS_STATUS_ORDER } from "./welcome-projects-scene";
import {
  TASKS_BEATS,
  TASKS_CHEVRON_TURN_MS,
  TASKS_CURSOR,
  TASKS_DESKTOP_TIMELINE,
  TASKS_TOUCH,
  TASKS_NEW_PRIORITY,
  TASKS_NEW_STATUS,
  TASKS_NEW_TASK,
  TASKS_STILL,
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
  TASKS_PRIORITY_DRAGS,
  TASKS_PRIORITY_WHEEL,
  TASKS_STATUS_DRAGS,
  TASKS_STATUS_WHEEL,
  tasksNewPriority,
  tasksNewStatus,
  tasksOptionHovered,
  tasksSubtaskAddActive,
  tasksSubtaskCaretOn,
  tasksSubtaskCount,
  tasksSubtaskDraft,
  tasksSubtaskStatus,
  tasksTouches,
} from "./welcome-tasks-scene";

const B = TASKS_BEATS;
const TITLE = "Write chapter 2";
const SUBTASK_TITLES = ["Outline the scenes", "Write the first draft"] as const;

/** Every step of the scene, for properties that must hold throughout. */
function moments(step = 10): number[] {
  return Array.from({ length: Math.floor(B.end / step) + 1 }, (_, index) => index * step);
}

describe("welcome tasks scene", () => {
  it("keeps its beats in order", () => {
    const beats = Object.values(B);
    expect(beats).toEqual([...beats].sort((a, b) => a - b));
  });

  it("keeps every fraction between 0 and 1", () => {
    for (const elapsed of moments()) {
      const scroll = tasksListScroll(elapsed);
      const swiped = tasksListScroll(elapsed, true);
      for (const value of [scroll.status, scroll.priority, swiped.status, swiped.priority, ...Object.values(tasksTouches(elapsed))]) {
        expect(value).toBeGreaterThanOrEqual(0);
        expect(value).toBeLessThanOrEqual(1);
      }
    }
  });

  it("picks a status and a priority the menus list, other than the ones a new task starts with", () => {
    expect(PROJECTS_STATUS_ORDER).toContain(TASKS_NEW_STATUS);
    expect(PROJECTS_PRIORITY_ORDER).toContain(TASKS_NEW_PRIORITY);
    expect(TASKS_NEW_TASK.status).not.toBe(TASKS_NEW_STATUS);
    expect(TASKS_NEW_TASK.priority).not.toBe(TASKS_NEW_PRIORITY);
  });

  it("types the task into the add row, adds it with Enter, and keeps the field open and empty", () => {
    expect(tasksAddActive(B.addTap - 1)).toBe(false);
    expect(tasksAddActive(B.addTap)).toBe(true);
    expect(tasksDraft(B.taskTypeStart, TITLE)).toBe("");
    expect(tasksDraft((B.taskTypeStart + B.taskTypeEnd) / 2, TITLE).length).toBeGreaterThan(0);
    expect(tasksDraft(B.taskTypeEnd, TITLE)).toBe(TITLE);
    expect(tasksAdded(B.taskSubmit - 1)).toBe(false);
    expect(tasksDraft(B.taskSubmit - 1, TITLE)).toBe(TITLE);
    expect(tasksAdded(B.taskSubmit)).toBe(true);
    expect(tasksDraft(B.taskSubmit, TITLE)).toBe("");
    expect(tasksAddActive(B.taskSubmit)).toBe(true);
    expect(tasksCaretOn((B.taskTypeStart + B.taskTypeEnd) / 2)).toBe(true);
  });

  it("closes the add field with the tap on the new task's chevron, which expands the task", () => {
    expect(tasksAddActive(B.expandTap - 1)).toBe(true);
    expect(tasksExpanded(B.expandTap - 1)).toBe(false);
    expect(tasksAddActive(B.expandTap)).toBe(false);
    expect(tasksCaretOn(B.expandTap)).toBe(false);
    expect(tasksExpanded(B.expandTap)).toBe(true);
    expect(tasksExpanded(TASKS_STILL)).toBe(true);
  });

  it("turns the new task's chevron down over the toggle's transition once the tap expands the task", () => {
    expect(tasksChevronTurn(B.expandTap - 1)).toBe(0);
    expect(tasksChevronTurn(B.expandTap)).toBe(0);
    const middle = tasksChevronTurn(B.expandTap + TASKS_CHEVRON_TURN_MS / 2);
    expect(middle).toBeGreaterThan(0);
    expect(middle).toBeLessThan(1);
    expect(tasksChevronTurn(B.expandTap + TASKS_CHEVRON_TURN_MS)).toBe(1);
    expect(tasksChevronTurn(TASKS_STILL)).toBe(1);
    let previous = 0;
    for (const moment of moments()) {
      const turn = tasksChevronTurn(moment);
      expect(turn).toBeGreaterThanOrEqual(previous);
      previous = turn;
    }
  });

  it("types each subtask into the add-subtask row and adds it with Enter, keeping the field open until the status tap", () => {
    expect(TASKS_SUBTASKS).toHaveLength(SUBTASK_TITLES.length);
    expect(tasksSubtaskAddActive(B.subtaskAddTap - 1)).toBe(false);
    expect(tasksSubtaskAddActive(B.subtaskAddTap)).toBe(true);
    expect(tasksSubtaskDraft(B.subtaskAddTap, SUBTASK_TITLES)).toBe("");
    expect(tasksSubtaskDraft(B.firstSubtaskTypeEnd, SUBTASK_TITLES)).toBe(SUBTASK_TITLES[0]);
    expect(tasksSubtaskCount(B.firstSubtaskSubmit - 1)).toBe(0);
    expect(tasksSubtaskCount(B.firstSubtaskSubmit)).toBe(1);
    expect(tasksSubtaskDraft(B.firstSubtaskSubmit, SUBTASK_TITLES)).toBe("");
    expect(tasksSubtaskDraft((B.secondSubtaskTypeStart + B.secondSubtaskTypeEnd) / 2, SUBTASK_TITLES).length).toBeGreaterThan(0);
    expect(tasksSubtaskDraft(B.secondSubtaskTypeEnd, SUBTASK_TITLES)).toBe(SUBTASK_TITLES[1]);
    expect(tasksSubtaskCount(B.secondSubtaskSubmit)).toBe(2);
    expect(tasksSubtaskDraft(B.secondSubtaskSubmit, SUBTASK_TITLES)).toBe("");
    expect(tasksSubtaskCaretOn((B.firstSubtaskTypeStart + B.firstSubtaskTypeEnd) / 2)).toBe(true);
    expect(tasksSubtaskCaretOn((B.secondSubtaskTypeStart + B.secondSubtaskTypeEnd) / 2)).toBe(true);
    expect(tasksSubtaskAddActive(B.statusTap - 1)).toBe(true);
    expect(tasksSubtaskAddActive(B.statusTap)).toBe(false);
    expect(tasksSubtaskCaretOn(B.statusTap)).toBe(false);
    expect(tasksSubtaskCount(TASKS_STILL)).toBe(2);
  });

  it("never shows both add fields open at once", () => {
    for (const elapsed of moments()) expect(tasksAddActive(elapsed) && tasksSubtaskAddActive(elapsed)).toBe(false);
  });

  it("adds the task as a new task starts, then sets its status and its priority from their menus", () => {
    expect(tasksNewStatus(B.statusPick - 1)).toBe(TASKS_NEW_TASK.status);
    expect(tasksNewStatus(B.statusPick)).toBe(TASKS_NEW_STATUS);
    expect(tasksNewPriority(B.priorityPick - 1)).toBe(TASKS_NEW_TASK.priority);
    expect(tasksNewPriority(B.priorityPick)).toBe(TASKS_NEW_PRIORITY);
  });

  it("sets the first subtask in progress from its status menu, after the task's own status", () => {
    expect(TASKS_SUBTASKS[0]?.status).not.toBe(TASKS_NEW_STATUS);
    expect(tasksSubtaskStatus(B.subtaskStatusPick - 1, 0)).toBe(TASKS_SUBTASKS[0]?.status);
    expect(tasksSubtaskStatus(B.subtaskStatusPick, 0)).toBe(TASKS_NEW_STATUS);
    expect(B.subtaskStatusTap).toBeGreaterThan(B.statusPick);
    expect(B.subtaskStatusTap).toBeGreaterThan(B.secondSubtaskSubmit);
  });

  it("opens one cell menu at a time, highlighting its cell from the hover before the tap", () => {
    expect(tasksCellMenu(B.statusTap - 1)).toBeNull();
    expect(tasksCellHighlighted(B.statusTap - 1, "status")).toBe(true);
    expect(tasksCellMenu(B.statusTap)).toBe("status");
    expect(tasksOptionHovered(B.statusPick - 1, "status")).toBe(true);
    expect(tasksCellMenu(B.statusPick)).toBeNull();
    expect(tasksCellHighlighted(B.statusPick, "status")).toBe(false);
    expect(tasksCellHighlighted(B.statusTap, "priority")).toBe(false);
    expect(tasksCellHighlighted(B.statusTap, "subtaskStatus")).toBe(false);
    expect(tasksCellMenu(B.subtaskStatusTap)).toBe("subtaskStatus");
    expect(tasksOptionHovered(B.subtaskStatusPick - 1, "subtaskStatus")).toBe(true);
    expect(tasksCellMenu(B.subtaskStatusPick)).toBeNull();
    expect(tasksCellMenu(B.priorityTap)).toBe("priority");
    expect(tasksCellMenu(B.priorityPick)).toBeNull();
    expect(tasksTouches(B.statusTap - FILM_TAP_MS / 2).status).toBeGreaterThan(0);
  });

  it("scrolls the list to each cell before its tap", () => {
    expect(tasksListScroll(B.statusScrollStart)).toEqual({ status: 0, priority: 0 });
    expect(tasksListScroll(B.statusTap)).toEqual({ status: 1, priority: 0 });
    expect(tasksListScroll(B.priorityTap)).toEqual({ status: 1, priority: 1 });
  });

  it("drags the list on a phone only while the finger does, one long drag for each cell, done before the cell's tap", () => {
    for (const drags of [TASKS_STATUS_DRAGS, TASKS_PRIORITY_DRAGS]) expect(drags).toHaveLength(1);
    expect(B.statusScrollEnd).toBe(B.statusScrollStart + welcomeSwipeLength(1));
    expect(B.priorityScrollEnd).toBe(B.priorityScrollStart + welcomeSwipeLength(1));
    expect(tasksListScroll(B.statusScrollStart, true)).toEqual({ status: 0, priority: 0 });
    expect(tasksListScroll(B.statusScrollEnd, true)).toEqual({ status: 1, priority: 0 });
    expect(tasksListScroll(B.priorityScrollEnd, true)).toEqual({ status: 1, priority: 1 });
    expectScrollFollowsDrags(TASKS_STATUS_DRAGS, (elapsed) => tasksListScroll(elapsed, true).status);
    expectScrollFollowsDrags(TASKS_PRIORITY_DRAGS, (elapsed) => tasksListScroll(elapsed, true).priority);
  });

  it("scrolls the list with the desktop wheel over the beats the phone's finger drags it on", () => {
    for (const [drags, wheel] of [[TASKS_STATUS_DRAGS, TASKS_STATUS_WHEEL], [TASKS_PRIORITY_DRAGS, TASKS_PRIORITY_WHEEL]] as const) {
      expect(wheel.start).toBe(drags[0]?.move.start);
      expect(wheel.end).toBeLessThanOrEqual(drags[0]?.press.end ?? 0);
    }
    expect(tasksListScroll(TASKS_STATUS_WHEEL.end)).toEqual({ status: 1, priority: 0 });
  });

  it("turns the desktop wheel soon after the step before each scroll and moves the pointer on as soon as it stops", () => {
    const real = (base: number) => welcomeTimelineReal(TASKS_DESKTOP_TIMELINE, base);
    const script = welcomeTimelineScript(TASKS_DESKTOP_TIMELINE, TASKS_CURSOR);
    const cases = [
      { before: B.secondSubtaskSubmit, wheel: TASKS_STATUS_WHEEL, target: "tasks-status" },
      { before: B.subtaskStatusPick, wheel: TASKS_PRIORITY_WHEEL, target: "tasks-priority" },
    ];
    for (const { before, wheel, target } of cases) {
      const start = real(wheel.start);
      expect(start - real(before)).toBeGreaterThan(0);
      expect(start - real(before)).toBeLessThanOrEqual(400);
      expect(real(wheel.end) - start).toBe(wheel.end - wheel.start);
      expect(script.find((stop) => stop.target === target)?.depart).toBe(real(wheel.end));
      for (let elapsed = start; elapsed <= real(wheel.end); elapsed += 10) {
        expect(tasksListScroll(elapsed, false, TASKS_DESKTOP_TIMELINE)).toEqual(tasksListScroll(wheel.start + elapsed - start));
      }
    }
    expect(TASKS_DESKTOP_TIMELINE.end).toBeLessThan(B.end);
  });

  it("shows the added task with its new status and priority, every menu closed, in its still frame", () => {
    expect(tasksAdded(TASKS_STILL)).toBe(true);
    expect(tasksNewStatus(TASKS_STILL)).toBe(TASKS_NEW_STATUS);
    expect(tasksNewPriority(TASKS_STILL)).toBe(TASKS_NEW_PRIORITY);
    expect(tasksSubtaskStatus(TASKS_STILL, 0)).toBe(TASKS_NEW_STATUS);
    expect(tasksSubtaskStatus(TASKS_STILL, 1)).toBe(TASKS_SUBTASKS[1]?.status);
    expect(tasksCellMenu(TASKS_STILL)).toBeNull();
    expect(Object.values(tasksTouches(TASKS_STILL)).every((touch) => touch === 0)).toBe(true);
  });

  it("clicks with the desktop pointer on the beats the touches land on, resting on each control through its press", () => {
    expect(welcomeCursorScriptOrdered(TASKS_CURSOR)).toBe(true);
    const clicks = TASKS_CURSOR.filter((stop) => stop.press);
    expect(clicks.map((stop) => [stop.target, stop.press?.end])).toEqual([
      ["tasks-add", B.addTap],
      ["tasks-expand", B.expandTap],
      ["tasks-subtask-add", B.subtaskAddTap],
      ["tasks-status", B.statusTap],
      ["tasks-status-option", B.statusPick],
      ["tasks-subtask-status", B.subtaskStatusTap],
      ["tasks-status-option", B.subtaskStatusPick],
      ["tasks-priority", B.priorityTap],
      ["tasks-priority-option", B.priorityPick],
    ]);
    for (const stop of clicks) {
      const press = stop.press;
      if (!press) continue;
      expect(press.start).toBe(press.end - FILM_TAP_MS);
      for (let elapsed = press.start; elapsed <= press.end; elapsed += 10) expect(welcomeCursorHovered(TASKS_CURSOR, elapsed)).toBe(stop.target);
    }
  });

  it("types into each add row under a text beam, staying in sight while the subtasks are typed, and reaches each cell only once the list has scrolled to it", () => {
    expect(TASKS_CURSOR.find((stop) => stop.target === "tasks-add")?.glyph).toBe("text");
    expect(TASKS_CURSOR.find((stop) => stop.target === "tasks-expand")?.glyph).toBe("pointer");
    expect(TASKS_CURSOR.find((stop) => stop.target === "tasks-subtask-add")?.glyph).toBe("text");
    expect(TASKS_CURSOR.find((stop) => stop.target === "tasks-expand")?.depart).toBeGreaterThanOrEqual(B.taskSubmit);
    const status = TASKS_CURSOR.find((stop) => stop.target === "tasks-status");
    const priority = TASKS_CURSOR.find((stop) => stop.target === "tasks-priority");
    expect(status?.glyph).toBe("pointer");
    expect(priority?.glyph).toBe("pointer");
    expect(status?.depart).toBeGreaterThan(B.statusScrollStart);
    expect(priority?.depart).toBeGreaterThan(B.priorityScrollStart);
    expect(welcomeCursorFrame(TASKS_CURSOR, B.secondSubtaskTypeStart).shown).toBe(1);
    expect(welcomeCursorHovered(TASKS_CURSOR, B.statusScrollStart)).toBe("tasks-subtask-add");
  });

  it("presses with the desktop pointer and the phone's touch exactly as the touches show, and the touch also drags the list to each cell", () => {
    for (let elapsed = 0; elapsed <= B.end; elapsed += 10) {
      const touched = Math.max(...Object.values(tasksTouches(elapsed)));
      expect(welcomeCursorFrame(TASKS_CURSOR, elapsed).pressed, `at ${elapsed}`).toBeCloseTo(touched);
    }
    const taps = [B.addTap, B.expandTap, B.subtaskAddTap, B.statusTap, B.statusPick, B.subtaskStatusTap, B.subtaskStatusPick, B.priorityTap, B.priorityPick];
    expectPressesOnTaps(TASKS_TOUCH, taps, B.end, [
      { content: PROJECTS_LIST_CONTENT_TARGET, drags: TASKS_STATUS_DRAGS, scrolled: (elapsed) => tasksListScroll(elapsed, true).status },
      { content: PROJECTS_LIST_CONTENT_TARGET, drags: TASKS_PRIORITY_DRAGS, scrolled: (elapsed) => tasksListScroll(elapsed, true).priority },
    ]);
  });

  it("drops the phone's touch out of view to the keyboard while the task and the subtasks are typed, and brings it back to drag the list", () => {
    expectTouchLeavesForTyping(TASKS_TOUCH, [
      { start: B.taskTypeStart, end: B.taskSubmit },
      { start: B.firstSubtaskTypeStart, end: B.secondSubtaskSubmit },
    ]);
    const keyboard = TASKS_TOUCH.findLastIndex((stop) => stop.below);
    expect(TASKS_TOUCH[keyboard + 1]).toMatchObject({ target: "projects-list", holds: PROJECTS_LIST_CONTENT_TARGET });
    const cells = (script: typeof TASKS_TOUCH) => script.filter((stop) => stop.press && !stop.holds).slice(-6).map((stop) => [stop.target, stop.press]);
    expect(cells(TASKS_TOUCH)).toEqual(cells(TASKS_CURSOR));
  });
});
