// @vitest-environment jsdom

/**
 * PR7a (`interaction.md`): each List row's scheduled label is a keyed lookup, not a scan of the Calendar events.
 *
 * Mounts the real `ProjectListView` with 50 tasks, the scheduled column shown, and one scheduled Calendar link per
 * task. `scheduledLabel` lives inline in the component, so the bench mounts it; the Projects and Calendar stores are
 * replaced by small mocks in the style of `ProjectListView.test.ts`. The Calendar mock's `sourceEvents` count the
 * events read from them. Task `i` links to the event at position `i * events / tasks`, so the lookups reach every
 * part of the list.
 *
 * Counted unit: Calendar events read per loaded task while the list mounts, beyond the one pass that indexes the
 * events by id. Before PR7a each row ran `sourceEvents.find` up to its linked event, 99 reads per task with 200 events
 * and 981 with 2,000. The list now reads every event once per Calendar change and each row looks its events up, so
 * the per-row reads are `ROW_READS_PER_TASK` (0) at both sizes, which is "Done when" (label cost per row is constant
 * in the number of Calendar events). The median mount time is printed, not asserted.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CalendarEvent } from "$lib/calendar/types";
import type { ProjectSection, ProjectStatus, ProjectTask, ProjectTaskEventLink } from "$lib/projects/types";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";
import { countReads, createWorkCounter } from "../bench-kit/work";
import ProjectListView from "$lib/components/projects/list/ProjectListView.svelte";

const TASK_COUNT = 50;
const SMALL_EVENTS = 200;
const LARGE_EVENTS = 2_000;
/** Event reads per row beyond the one indexing pass: each label is a map lookup. */
const ROW_READS_PER_TASK = 0;
/** The title input, the one primary cell every task row has. */
const TITLE_INPUT = "input[data-collection-cell-primary]";
const PROJECT_ID = "project";

const world = vi.hoisted(() => ({
  sourceEvents: [] as unknown[],
  links: new Map<string, unknown[]>(),
}));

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
    eventLinksForTask: (taskId: string) => world.links.get(taskId) ?? [],
  });
  return { getProjects, useProjects: getProjects };
});

vi.mock("$lib/stores/calendar.svelte", () => ({
  getCalendar: () => ({
    events: [],
    get sourceEvents() {
      return world.sourceEvents;
    },
  }),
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

function event(index: number): CalendarEvent {
  const day = String(1 + (index % 28)).padStart(2, "0");
  return { id: `event-${index}`, projectId: PROJECT_ID, start: `2027-03-${day}T09:00:00`, end: `2027-03-${day}T10:00:00` } as CalendarEvent;
}

function link(taskId: string, eventId: string): ProjectTaskEventLink {
  return { taskId, eventId, linkKind: "scheduled", createdAt: "" } as ProjectTaskEventLink;
}

const tasks = Array.from({ length: TASK_COUNT }, (_, index) => task(index));

function props(): ComponentProps<typeof ProjectListView> {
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
    taskListColumns: ["scheduled"],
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

/** Mount the list over `eventCount` events, then unmount it, and return the events read per task and the rows mounted. */
function mountWithEvents(eventCount: number) {
  const counter = createWorkCounter();
  const events = Array.from({ length: eventCount }, (_, index) => event(index));
  world.links = new Map(tasks.map((item, index) => [item.id, [link(item.id, `event-${Math.floor(index * eventCount / TASK_COUNT)}`)]]));
  world.sourceEvents = countReads(events, "events", counter);
  const target = document.createElement("div");
  document.body.append(target);
  const component = mount(ProjectListView, { target, props: props() });
  flushSync();
  const mountedRows = target.querySelectorAll(TITLE_INPUT).length;
  void unmount(component);
  target.remove();
  return { readsPerTask: (counter.get("events") - eventCount) / TASK_COUNT, mountedRows };
}

/** Time two mounts over `eventCount` events and return the counts of the last one. */
async function measure(eventCount: number): Promise<ReturnType<typeof mountWithEvents>> {
  let result = { readsPerTask: 0, mountedRows: 0 };
  reportTiming(await medianTime(`pr7a list mount, ${TASK_COUNT} tasks, ${eventCount} events`, () => {
    result = mountWithEvents(eventCount);
  }, { runs: 2, warmup: 0 }));
  return result;
}

describe("PR7a: scheduled label reads per List row", () => {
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

  it("reads no Calendar events per row beyond one indexing pass", async () => {
    const small = await measure(SMALL_EVENTS);
    const large = await measure(LARGE_EVENTS);

    reportCount("pr7a events read per task beyond indexing", {
      [`at${SMALL_EVENTS}`]: small.readsPerTask,
      [`at${LARGE_EVENTS}`]: large.readsPerTask,
    });

    expect(small.mountedRows).toBe(TASK_COUNT);
    expect(large.mountedRows).toBe(TASK_COUNT);
    expect(small.readsPerTask).toBe(ROW_READS_PER_TASK);
    expect(large.readsPerTask).toBe(ROW_READS_PER_TASK);
  });
});
