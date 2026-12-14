// @vitest-environment jsdom

/**
 * PR6a (`interaction.md`): the Gantt view's row helpers are quadratic.
 *
 * Mounts the real `ProjectGanttView` with 50 and then 200 dated tasks in one section, each task blocking the next.
 * The helpers live inline in the component (`ganttRowsForSection`, `ganttSubtaskRows`, `ganttEdgesFrom`,
 * `ganttConflictsForTask`), so the bench mounts it. The Projects store is a small mock that serves the
 * dependencies. The Gantt timeline module is wrapped by a passthrough mock: `buildProjectGanttTimeline` runs as it
 * does in the app and its returned `rows` and `dependencyEdges` count the entries the component reads from them.
 * "Done when" names 5,000 tasks; mounting that many rows in jsdom takes far longer than a bench file may, so the
 * bench pins the growth between two modest sizes, which is what makes the helpers quadratic or linear.
 *
 * Counted unit: timeline rows and dependency edges the component reads while it mounts. At the pin each of the `n`
 * top-level rows filters all `n` rows in `ganttSubtaskRows`, and the component's other passes (sections, lookups,
 * rendering) read each row four more times, `n * n + 4 * n` row reads. Each row also filters all `n - 1` edges twice (`ganttEdgesFrom` and
 * `ganttConflictsForTask`) after one pass over them, `(2 * n + 1) * (n - 1)` edge reads. That gives `READS_SMALL`
 * (7,649) at 50 tasks and `READS_LARGE` (120,599) at 200, a ratio near 16 for four times the tasks. "Done when"
 * (Gantt derive time is linear) expects a constant number of reads per task: the ratio falls to 4, for example
 * about `6 * n` reads with rows and edges grouped once per derive. The median mount time is printed, not asserted.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type * as GanttModule from "$lib/projects/scheduling/gantt";
import type { ProjectSection, ProjectStatus, ProjectTask, ProjectTaskDependency } from "$lib/projects/types";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";
import ProjectGanttView from "$lib/components/projects/views/ProjectGanttView.svelte";

const SMALL_TASKS = 50;
const LARGE_TASKS = 200;
/** `n * n + 4 * n` row reads plus `(2 * n + 1) * (n - 1)` edge reads at 50 tasks: 2,700 plus 4,949. */
const READS_SMALL = 7_649;
/** The same at 200 tasks: 40,800 plus 79,799. */
const READS_LARGE = 120_599;
const PROJECT_ID = "project";
/** Days the tasks span; keeps the timeline's day ticks, which every row repeats, few. */
const SPAN_DAYS = 14;

const world = vi.hoisted(() => ({
  dependencies: [] as unknown[],
  /** Reads of the built timelines' rows and edges, set once the timeline module is evaluated. */
  reads: null as null | { get(label: string): number; reset(): void },
}));

vi.mock("$lib/projects/scheduling/gantt", async (importOriginal) => {
  const actual = await importOriginal<typeof GanttModule>();
  const { countReads, createWorkCounter } = await import("../bench-kit/work");
  const counter = createWorkCounter();
  world.reads = counter;
  return {
    ...actual,
    buildProjectGanttTimeline: (input: Parameters<typeof actual.buildProjectGanttTimeline>[0]) => {
      const timeline = actual.buildProjectGanttTimeline(input);
      return {
        ...timeline,
        rows: countReads(timeline.rows, "rows", counter),
        dependencyEdges: countReads(timeline.dependencyEdges, "edges", counter),
      };
    },
  };
});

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

/** Mount the Gantt over `taskCount` chained tasks, unmount it, and return the timeline entries it read. */
function mountGantt(taskCount: number) {
  const tasks = Array.from({ length: taskCount }, (_, index) => task(index));
  world.dependencies = tasks.slice(1).map((blocked, index) => dependency(tasks[index] as ProjectTask, blocked));
  const reads = world.reads;
  if (!reads) throw new Error("the Gantt timeline module is not loaded");
  reads.reset();
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(ProjectGanttView, { target, props: props(tasks) });
  flushSync();
  const mountedRows = target.querySelectorAll("[data-gantt-track]").length;
  const rows = reads.get("rows");
  const edges = reads.get("edges");
  void unmount(component);
  target.remove();
  return { rows, edges, total: rows + edges, mountedRows };
}

/** Time `runs` Gantt mounts over `taskCount` tasks and return the reads of the last one. */
async function measure(taskCount: number, runs: number): Promise<ReturnType<typeof mountGantt>> {
  let result = { rows: 0, edges: 0, total: 0, mountedRows: 0 };
  reportTiming(await medianTime(`pr6a Gantt mount, ${taskCount} tasks`, () => {
    result = mountGantt(taskCount);
  }, { runs, warmup: 0 }));
  return result;
}

describe("PR6a: Gantt helper reads", () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it("reads timeline rows and edges quadratically in the tasks", async () => {
    const small = await measure(SMALL_TASKS, 3);
    const large = await measure(LARGE_TASKS, 1);

    reportCount(`pr6a timeline reads at ${SMALL_TASKS} tasks`, small);
    reportCount(`pr6a timeline reads at ${LARGE_TASKS} tasks`, large);
    reportCount("pr6a timeline reads growth", { ratio: (large.total / small.total).toFixed(2), tasksRatio: LARGE_TASKS / SMALL_TASKS });

    expect(small.mountedRows).toBe(SMALL_TASKS);
    expect(large.mountedRows).toBe(LARGE_TASKS);
    expect(small.total).toBe(READS_SMALL);
    expect(large.total).toBe(READS_LARGE);
  });
});
