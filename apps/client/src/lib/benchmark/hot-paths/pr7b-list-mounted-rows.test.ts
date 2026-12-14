// @vitest-environment jsdom

/**
 * PR7b (`interaction.md`): the List mounts every loaded row.
 *
 * Mounts the real `ProjectListView` over two loaded sizes, 50 and 200 tasks in one section, with the status column
 * shown. The Projects and Calendar stores are replaced by small mocks in the style of `ProjectListView.test.ts`, with
 * no relationship rows, so the mount cost is the rows themselves. "Done when" names 5,000 loaded tasks; mounting
 * that many rows in jsdom takes far longer than a bench file may, so the bench pins the ratio of mounted rows to
 * loaded rows at two modest sizes instead, which is what windowing changes.
 *
 * Counted unit: mounted task rows, each found by its title input (`input[data-collection-cell-primary]`). At the pin
 * `ProjectListTaskRows` renders one row per task in an unwindowed `{#each}`, a ratio of `MOUNTED_PER_LOADED` (1) at
 * both sizes. "Done when" (a bounded number of rows is mounted at 5,000 loaded) expects the mounted count to stop
 * growing with the loaded count: equal at both sizes once both exceed the viewport, so the ratio at 200 falls to a
 * quarter of the ratio at 50 or less. The median mount time is printed, not asserted.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectSection, ProjectStatus, ProjectTask } from "$lib/projects/types";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";
import ProjectListView from "$lib/components/projects/list/ProjectListView.svelte";

const SMALL_LIST = 50;
const LARGE_LIST = 200;
const MOUNTED_PER_LOADED = 1;
const PROJECT_ID = "project";
/** The title input, the one primary cell every task row has; the status column adds a second primary cell. */
const TITLE_INPUT = "input[data-collection-cell-primary]";

vi.mock("$lib/stores/projects.svelte", () => {
  const getProjects = () => ({
    customFields: [],
    subtasksForTask: () => [],
    subtasksForTaskIncludingArchived: () => [],
    statusById: () => undefined,
    dependenciesBlockingTask: () => [],
    dependenciesBlockedByTask: () => [],
    tagsForTask: () => [],
    customFieldOptionsForField: () => [],
    customFieldValueForTask: () => undefined,
    customFieldOptionValuesForTask: () => [],
    eventLinksForTask: () => [],
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/stores/calendar.svelte", () => ({
  getCalendar: () => ({ events: [], sourceEvents: [] }),
}));

vi.mock("$lib/stores/theme.svelte", async () => {
  const { lightTheme } = await import("$lib/themes");
  return { getTheme: () => ({ current: lightTheme }) };
});

vi.mock("$lib/vault/config", () => ({ensureConfigLoaded: async () => undefined, getConfigKey: <T>(_key: string, fallback: T) => fallback, setConfigKey: () => undefined, configKeyChanged: () => false, onConfigChangedElsewhere: () => () => undefined}));

const section = { id: "section", projectId: PROJECT_ID, name: "Section", orderKey: "1000", createdAt: "", updatedAt: "" } as ProjectSection;
const statuses: ProjectStatus[] = [
  { id: "todo", projectId: PROJECT_ID, name: "To do", category: "active", color: 0, orderKey: "1", terminal: false, createdAt: "", updatedAt: "" } as ProjectStatus,
];

function task(index: number): ProjectTask {
  const id = `task-${String(index).padStart(5, "0")}`;
  return {
    id, projectId: PROJECT_ID, sectionId: "section", statusId: "todo", title: id, description: "", priority: "none",
    taskType: "task", sectionOrderKey: id, statusOrderKey: id, milestone: false, createdAt: "", updatedAt: "",
  } as ProjectTask;
}

function props(tasks: ProjectTask[]): ComponentProps<typeof ProjectListView> {
  const noop = () => undefined;
  return {
    selectedProjectId: PROJECT_ID,
    sections: [section],
    statuses,
    priorities: [],
    tasks,
    allProjectTasks: tasks,
    listTaskGroups: [],
    taskGroupBy: "section",
    taskSortMode: "manual",
    taskSortDirection: "asc",
    taskListColumns: ["status"],
    taskListColumnWidths: {},
    projectCustomFields: [],
    selectedTaskId: null,
    selectedTaskIds: [],
    showArchivedTasks: false,
    onOpenTask: noop,
    onSelectedTaskIdsChange: noop,
    onTaskListColumnWidthsChange: async () => undefined,
    onNeedMore: noop,
  };
}

/** Mount the list over `taskCount` loaded tasks, count its mounted rows, and unmount it. */
function mountedRows(taskCount: number): number {
  const tasks = Array.from({ length: taskCount }, (_, index) => task(index));
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(ProjectListView, { target, props: props(tasks) });
  flushSync();
  const rows = target.querySelectorAll(TITLE_INPUT).length;
  void unmount(component);
  target.remove();
  return rows;
}

/** Time `runs` mounts of the list over `taskCount` tasks and return the rows the last one mounted. */
async function measure(taskCount: number, runs: number): Promise<number> {
  let rows = 0;
  reportTiming(await medianTime(`pr7b list mount, ${taskCount} tasks`, () => {
    rows = mountedRows(taskCount);
  }, { runs, warmup: 0 }));
  return rows;
}

describe("PR7b: List rows mounted per loaded row", () => {
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    });
  });

  afterEach(() => {
    document.body.replaceChildren();
    vi.unstubAllGlobals();
  });

  it("mounts every loaded row at both sizes", async () => {
    const small = await measure(SMALL_LIST, 3);
    const large = await measure(LARGE_LIST, 1);

    reportCount("pr7b mounted rows", {
      [`at${SMALL_LIST}`]: small,
      [`at${LARGE_LIST}`]: large,
      ratioAtSmall: small / SMALL_LIST,
      ratioAtLarge: large / LARGE_LIST,
    });

    expect(small / SMALL_LIST).toBe(MOUNTED_PER_LOADED);
    expect(large / LARGE_LIST).toBe(MOUNTED_PER_LOADED);
  });
});
