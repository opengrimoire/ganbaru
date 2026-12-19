// @vitest-environment jsdom

/**
 * PR1 (`interaction.md`): a task toggle keeps every loaded List page and reads them again in one request.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and one project of 500 tasks with five List pages loaded. Then the real
 * `toggleTaskDone` marks a task on the last page done.
 *
 * Counted units: the reads the toggle causes (`projects_load_task_view`, `projects_refresh_workspace`, and
 * `projects_load_workspace`) and the List pages shown afterwards. Before PR1 the toggle reloaded the first page
 * only, leaving one page of five. "Done when" (a toggle with five pages loaded keeps five pages and issues at most
 * one read) expects one read and five pages.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getProjects } from "$lib/stores/projects.svelte";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { createProjectsFixture } from "../bench-kit/fixtures/projects";
import { reportCount } from "../bench-kit/timer";

const LIST_PAGE_SIZE = 100;
const PAGES = 5;
const READS_PER_TOGGLE = 1;

describe("PR1: a task toggle with five List pages loaded", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
  });

  it("keeps every loaded page, in the same order, with one read", async () => {
    const fixture = createProjectsFixture({ projectCount: 1, tasksPerProject: PAGES * LIST_PAGE_SIZE, dense: false });
    const [projectId] = fixture.projectIds;
    if (!projectId) throw new Error("fixture has no project");
    const counting = installCountingIpc(fixture.handlers());
    ipc = counting;
    const projects = getProjects();
    const viewHost = hostProjectsView(projects);
    host = viewHost;
    await projects.ensureLoaded();
    await viewHost.drain();
    for (let page = 1; page < PAGES; page += 1) {
      viewHost.taskQuery.loadNextList(viewHost.selectedTaskIds);
      await viewHost.drain();
    }
    const before = projects.taskViewPage?.tasks.map((task) => task.id) ?? [];
    expect(before).toHaveLength(PAGES * LIST_PAGE_SIZE);

    const task = projects.taskById(fixture.taskId(projectId, PAGES * LIST_PAGE_SIZE - 10));
    if (!task) throw new Error("the toggled task is not loaded");
    counting.reset();
    await projects.toggleTaskDone(task);
    await viewHost.drain();

    const reads = counting.calls("projects_load_task_view")
      + counting.calls("projects_refresh_workspace")
      + counting.calls("projects_load_workspace");
    const after = projects.taskViewPage?.tasks ?? [];
    reportCount("pr1 toggle with five pages loaded", { reads, pagesKept: after.length / LIST_PAGE_SIZE });

    expect(reads).toBeLessThanOrEqual(READS_PER_TOGGLE);
    expect(after.map((row) => row.id)).toEqual(before);
    expect(after.find((row) => row.id === task.id)?.statusId).toBe(projects.doneStatus(projectId)?.id);
    expect(counting.unhandled()).toEqual([]);
  });
});
