// @vitest-environment jsdom

/**
 * Scoreboard row 16: list pages still loaded after a task is marked done in a long project.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and a 5,000-task fixture. Five list pages load through the controller's own
 * `loadNextList`; then the real `toggleTaskDone` commits through `projects_apply_task_bulk`. The commit bumps the
 * store's task mutation revision, which is part of the controller's query key, so the list reloads once with
 * every loaded row in one read and the five pages stay.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getProjects } from "$lib/stores/projects.svelte";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { largeProjectFixture } from "../bench-kit/fixtures/projects";
import { reportCount } from "../bench-kit/timer";

const LIST_PAGE_SIZE = 100;
const PAGES_BEFORE_TOGGLE = 5;

describe("row 16: task pages kept after marking a task done", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
  });

  it("keeps all five pages after one task on the third page is marked done", async () => {
    const fixture = largeProjectFixture();
    const [projectId] = fixture.projectIds;
    if (!projectId) throw new Error("fixture has no project");
    ipc = installCountingIpc(fixture.handlers());
    const projects = getProjects();
    host = hostProjectsView(projects);

    await projects.ensureLoaded();
    await host.drain();
    expect(projects.selectedProjectId).toBe(projectId);
    expect(host.taskQuery.queryReady).toBe(true);
    expect(projects.taskViewPage?.tasks).toHaveLength(LIST_PAGE_SIZE);

    for (let page = 1; page < PAGES_BEFORE_TOGGLE; page += 1) {
      host.taskQuery.loadNextList(host.selectedTaskIds);
      await host.drain();
    }
    const loadedBefore = projects.taskViewPage?.tasks.length ?? 0;
    const heldBefore = projects.tasksForProject(projectId).length;
    expect(loadedBefore).toBe(PAGES_BEFORE_TOGGLE * LIST_PAGE_SIZE);
    expect(heldBefore).toBe(PAGES_BEFORE_TOGGLE * LIST_PAGE_SIZE);
    expect(ipc.calls("projects_load_task_view")).toBe(PAGES_BEFORE_TOGGLE);

    ipc.reset();
    const target = projects.taskById(fixture.taskId(projectId, 2 * LIST_PAGE_SIZE + 50));
    if (!target) throw new Error("toggle target is not loaded");
    await projects.toggleTaskDone(target);
    await host.drain();

    expect(ipc.calls("projects_apply_task_bulk")).toBe(1);
    expect(projects.taskById(target.id)?.statusId).toBe(projects.doneStatus(projectId)?.id);
    const shownAfter = projects.taskViewPage?.tasks.length ?? 0;
    const heldAfter = projects.tasksForProject(projectId).length;
    const pageReloads = ipc.calls("projects_load_task_view");
    const pagesKept = shownAfter / LIST_PAGE_SIZE;
    reportCount("row 16 task pages after toggle", {
      pagesBefore: loadedBefore / LIST_PAGE_SIZE,
      pagesKept,
      shownTasksAfter: shownAfter,
      heldTasksAfter: heldAfter,
      pageReloads,
    });
    expect(pageReloads).toBe(1);
    expect(shownAfter).toBe(PAGES_BEFORE_TOGGLE * LIST_PAGE_SIZE);
    expect(pagesKept).toBe(PAGES_BEFORE_TOGGLE);
    expect(heldAfter).toBe(PAGES_BEFORE_TOGGLE * LIST_PAGE_SIZE);
    expect(ipc.unhandled()).toEqual([]);
  });
});
