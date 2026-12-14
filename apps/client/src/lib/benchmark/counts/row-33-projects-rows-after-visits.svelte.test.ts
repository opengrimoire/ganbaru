// @vitest-environment jsdom

/**
 * Scoreboard row 33: Projects rows held in memory after visiting many dense projects.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and a fixture of 20 projects whose tasks carry tag links, assignees, select
 * values, and dependencies. Each visit is the real `selectProject`, after which the hosted controller loads the
 * project's first list page. Rows are counted in the store's snapshot: tasks plus the task-scoped relationship rows.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getProjects, type ProjectsStore } from "$lib/stores/projects.svelte";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { denseProjectsFixture } from "../bench-kit/fixtures/projects";
import { reportCount } from "../bench-kit/timer";

const PROJECT_COUNT = 20;
const SHORT_VISITS = 5;
const LIST_PAGE_SIZE = 100;
/**
 * Visits take longer as held rows grow: in jsdom the twentieth visit takes about seven times the second, and the
 * whole run about nine seconds.
 */
const VISITS_TIMEOUT_MS = 30_000;

/** Tasks and task-scoped relationship rows the store holds, in total and outside the shown project. */
function heldRows(projects: ProjectsStore, shownProjectId: string) {
  const { snapshot } = projects;
  const relationships = snapshot.taskTagLinks.length + snapshot.taskPeople.length + snapshot.customFieldValues.length
    + snapshot.customFieldOptionValues.length + snapshot.dependencies.length + snapshot.eventLinks.length
    + snapshot.checklistItems.length + snapshot.taskChangeEvents.length;
  const tasks = snapshot.tasks.length;
  const shownTasks = projects.tasksForProject(shownProjectId).length;
  return { tasks, relationships, total: tasks + relationships, tasksOutsideShown: tasks - shownTasks };
}

describe("row 33: Projects rows held after project visits", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
  });

  it("holds the first page of every visited project", async () => {
    const fixture = denseProjectsFixture(PROJECT_COUNT);
    ipc = installCountingIpc(fixture.handlers());
    const projects = getProjects();
    host = hostProjectsView(projects);
    await projects.ensureLoaded();
    await host.drain();

    async function visit(projectId: string): Promise<void> {
      await projects.selectProject(projectId);
      await host?.drain();
      expect(projects.selectedProjectId).toBe(projectId);
      expect(projects.taskViewPage?.projectId).toBe(projectId);
      expect(projects.taskViewPage?.tasks).toHaveLength(LIST_PAGE_SIZE);
    }

    const visited = fixture.projectIds;
    for (const projectId of visited.slice(0, SHORT_VISITS)) await visit(projectId);
    const afterShort = heldRows(projects, visited[SHORT_VISITS - 1] ?? "");
    expect(ipc.calls("projects_load_task_view")).toBe(SHORT_VISITS);

    for (const projectId of visited.slice(SHORT_VISITS)) await visit(projectId);
    const afterLong = heldRows(projects, visited[PROJECT_COUNT - 1] ?? "");
    expect(ipc.calls("projects_load_task_view")).toBe(PROJECT_COUNT);

    const ratio = afterLong.total / afterShort.total;
    reportCount("row 33 Projects rows after 5 visits", afterShort);
    reportCount("row 33 Projects rows after 20 visits", afterLong);
    reportCount("row 33 Projects rows growth", { ratio: Number(ratio.toFixed(2)) });

    // A dense page of 100 tasks carries 200 tag links, 100 assignees, 100 select values, and 100 dependencies.
    const rowsPerVisit = LIST_PAGE_SIZE + 5 * LIST_PAGE_SIZE;
    expect(afterShort).toEqual({
      tasks: SHORT_VISITS * LIST_PAGE_SIZE,
      relationships: SHORT_VISITS * 5 * LIST_PAGE_SIZE,
      total: SHORT_VISITS * rowsPerVisit,
      tasksOutsideShown: (SHORT_VISITS - 1) * LIST_PAGE_SIZE,
    });
    expect(afterLong).toEqual({
      tasks: PROJECT_COUNT * LIST_PAGE_SIZE,
      relationships: PROJECT_COUNT * 5 * LIST_PAGE_SIZE,
      total: PROJECT_COUNT * rowsPerVisit,
      tasksOutsideShown: (PROJECT_COUNT - 1) * LIST_PAGE_SIZE,
    });
    expect(ratio).toBe(PROJECT_COUNT / SHORT_VISITS);
    expect(ipc.unhandled()).toEqual([]);
  }, VISITS_TIMEOUT_MS);
});
