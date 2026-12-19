// @vitest-environment jsdom

/**
 * PR6b (`interaction.md`): the Gantt view mounts a row and a bar for every dated task.
 *
 * Mounts the real `ProjectGanttView` with 50 and then 200 dated tasks in one section, each task blocking the next.
 * The Projects store is a small mock that serves the dependencies. "Done when" names 5,000 tasks; mounting that
 * many rows in jsdom takes far longer than a bench file may, so the bench pins the ratio of mounted rows to dated
 * tasks at two modest sizes instead, which is what windowing changes.
 *
 * Counted unit: mounted Gantt rows, each found by its bar track (`data-gantt-track`), and dependency line buttons.
 * At the pin the section's unwindowed `{#each}` mounts a row for every dated task, a ratio of `MOUNTED_PER_TASK` (1)
 * at both sizes, and each row mounts a line for every dependency it blocks (`ganttEdgesFrom`), tasks minus one for
 * the chain. "Done when" (mounted bars are bounded at 5,000 tasks) expects the mounted rows to stop growing
 * with the tasks: equal at both sizes once both exceed the viewport, so the ratio at 200 falls to a quarter of the
 * ratio at 50 or less. The median mount time is printed, not asserted.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ProjectSection, ProjectStatus, ProjectTask, ProjectTaskDependency } from "$lib/projects/types";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";
import ProjectGanttView from "$lib/components/projects/views/ProjectGanttView.svelte";

const SMALL_TASKS = 50;
const LARGE_TASKS = 200;
const MOUNTED_PER_TASK = 1;
const PROJECT_ID = "project";
/** Days the tasks span; keeps the timeline's day ticks, which every row repeats, few. */
const SPAN_DAYS = 14;
/** A dependency line button; its first child is the line stroke, which the bar and resize handles lack. */
const DEPENDENCY_LINE = ":scope > button > span.h-px";

const world = vi.hoisted(() => ({ dependencies: [] as unknown[] }));

vi.mock("$lib/stores/projects.svelte", () => {
  const useProjects = () => ({
    selectedProjectId: "project",
    get dependencies() {
      return world.dependencies;
    },
    applyDependencyCascade: async () => undefined,
    ensureTaskDetailData: async () => undefined,
    taskById: () => undefined,
    updateTask: async () => undefined,
  });
  return { useProjects, getProjects: useProjects };
});

const section = { id: "section", projectId: PROJECT_ID, name: "Section", orderKey: "1000", createdAt: "", updatedAt: "" } as ProjectSection;
const statuses: ProjectStatus[] = [
  { id: "todo", projectId: PROJECT_ID, name: "To do", category: "active", color: 0, orderKey: "1", terminal: false, createdAt: "", updatedAt: "" } as ProjectStatus,
];

function task(index: number): ProjectTask {
  const id = `task-${String(index).padStart(5, "0")}`;
  const day = 1 + (index % SPAN_DAYS);
  return {
    id, projectId: PROJECT_ID, sectionId: "section", statusId: "todo", title: id, description: "", priority: "none",
    taskType: "task", sectionOrderKey: id, statusOrderKey: id, milestone: false, createdAt: "", updatedAt: "",
    startDate: `2027-03-${String(day).padStart(2, "0")}`, dueDate: `2027-03-${String(day + 1).padStart(2, "0")}`,
  } as ProjectTask;
}

function dependency(blocking: ProjectTask, blocked: ProjectTask): ProjectTaskDependency {
  return { id: `${blocking.id}-${blocked.id}`, blockingTaskId: blocking.id, blockedTaskId: blocked.id, dependencyType: "blocks", createdAt: "" };
}

function props(tasks: ProjectTask[]): ComponentProps<typeof ProjectGanttView> {
  return {
    tasks,
    statuses,
    sections: [section],
    todayDate: "2027-03-08",
    onOpenTask: () => undefined,
    onToggleSectionCollapsed: () => undefined,
  };
}

/** Mount the Gantt over `taskCount` chained tasks, count its rows and dependency lines, and unmount it. */
function mountGantt(taskCount: number) {
  const tasks = Array.from({ length: taskCount }, (_, index) => task(index));
  world.dependencies = tasks.slice(1).map((blocked, index) => dependency(tasks[index] as ProjectTask, blocked));
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(ProjectGanttView, { target, props: props(tasks) });
  flushSync();
  const tracks = [...target.querySelectorAll("[data-gantt-track]")];
  const rows = tracks.length;
  const lines = tracks.reduce((sum, track) => sum + track.querySelectorAll(DEPENDENCY_LINE).length, 0);
  void unmount(component);
  target.remove();
  return { rows, lines };
}

/** Time `runs` Gantt mounts over `taskCount` tasks and return the counts of the last one. */
async function measure(taskCount: number, runs: number): Promise<{ rows: number; lines: number }> {
  let counts = { rows: 0, lines: 0 };
  reportTiming(await medianTime(`pr6b Gantt mount, ${taskCount} tasks`, () => {
    counts = mountGantt(taskCount);
  }, { runs, warmup: 0 }));
  return counts;
}

describe("PR6b: Gantt rows mounted per dated task", () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it("mounts every dated task's row and every dependency line at both sizes", async () => {
    const small = await measure(SMALL_TASKS, 3);
    const large = await measure(LARGE_TASKS, 1);

    reportCount("pr6b mounted Gantt rows", {
      [`rowsAt${SMALL_TASKS}`]: small.rows,
      [`rowsAt${LARGE_TASKS}`]: large.rows,
      [`linesAt${SMALL_TASKS}`]: small.lines,
      [`linesAt${LARGE_TASKS}`]: large.lines,
      ratioAtSmall: small.rows / SMALL_TASKS,
      ratioAtLarge: large.rows / LARGE_TASKS,
    });

    expect(small.rows / SMALL_TASKS).toBe(MOUNTED_PER_TASK);
    expect(large.rows / LARGE_TASKS).toBe(MOUNTED_PER_TASK);
    expect(small.lines).toBe(SMALL_TASKS - 1);
    expect(large.lines).toBe(LARGE_TASKS - 1);
  });
});
