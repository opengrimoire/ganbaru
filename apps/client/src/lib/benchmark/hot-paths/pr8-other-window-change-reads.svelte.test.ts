// @vitest-environment jsdom

/**
 * PR8 (`interaction.md`): another window's Projects change reads only the shown project it names, keeping its pages.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and two projects of 500 tasks each. The first project is shown with five list
 * pages loaded. Another window's change arrives the way it does in the app: a `projects-changed` window event whose
 * envelope carries a foreign source id and the active vault id, gathered by the store's own change channel for its
 * 300 ms quiet period and then handed to `refreshFromOtherWindow`.
 *
 * Counted units: the IPC reads the change causes (`projects_refresh_workspace` and `projects_load_task_view`) and
 * the list pages still shown afterwards. Before PR8 every change reloaded each shown project and its first page,
 * whatever it named: one workspace refresh and one page reload for either change, leaving one page of five. Now a
 * change naming a project no pane shows reads nothing, and a change naming the shown project reads its workspace
 * once and its five loaded pages in one List read; both keep five pages.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getProjects } from "$lib/stores/projects.svelte";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { VAULT_CHANGE_QUIET_MS } from "$lib/windows/vault-change-channel";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { createProjectsFixture } from "../bench-kit/fixtures/projects";
import { median, reportCount, reportTiming } from "../bench-kit/timer";

const LIST_PAGE_SIZE = 100;
const PAGES = 5;
const VAULT_ID = "bench-vault";
const OTHER_WINDOW_SOURCE = "bench-other-window";

/** Reads a change naming the shown project costs; a change naming another project costs none. */
const SHOWN_WORKSPACE_REFRESHES = 1;
const SHOWN_PAGE_RELOADS = 1;

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe("PR8: reads after another window's Projects change", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
    setActiveVaultIdentity(null);
  });

  it("reads only the shown project a change names and keeps its loaded pages", async () => {
    const fixture = createProjectsFixture({ projectCount: 2, tasksPerProject: PAGES * LIST_PAGE_SIZE, dense: false });
    const [shownProjectId, otherProjectId] = fixture.projectIds;
    if (!shownProjectId || !otherProjectId) throw new Error("fixture needs two projects");
    setActiveVaultIdentity(VAULT_ID);
    const counting = installCountingIpc(fixture.handlers());
    ipc = counting;
    const projects = getProjects();
    const viewHost = hostProjectsView(projects);
    host = viewHost;
    await projects.ensureLoaded();
    await viewHost.drain();
    expect(projects.selectedProjectId).toBe(shownProjectId);

    const loadPages = async () => {
      for (let page = (projects.taskViewPage?.tasks.length ?? 0) / LIST_PAGE_SIZE; page < PAGES; page += 1) {
        viewHost.taskQuery.loadNextList(viewHost.selectedTaskIds);
        await viewHost.drain();
      }
      expect(projects.taskViewPage?.tasks).toHaveLength(PAGES * LIST_PAGE_SIZE);
    };

    const changeFromOtherWindow = async (projectId: string) => {
      counting.reset();
      const started = performance.now();
      await counting.emit("projects-changed", {
        sourceId: OTHER_WINDOW_SOURCE,
        payload: { vaultId: VAULT_ID, keys: [projectId] },
      });
      await wait(VAULT_CHANGE_QUIET_MS + 50);
      await viewHost.drain();
      const elapsedMs = performance.now() - started - VAULT_CHANGE_QUIET_MS - 50;
      return {
        workspaceRefreshes: counting.calls("projects_refresh_workspace") + counting.calls("projects_load_workspace"),
        pageReloads: counting.calls("projects_load_task_view"),
        pagesKept: (projects.taskViewPage?.tasks.length ?? 0) / LIST_PAGE_SIZE,
        elapsedMs,
      };
    };

    await loadPages();
    const otherChanged = await changeFromOtherWindow(otherProjectId);
    await loadPages();
    const shownChanged = await changeFromOtherWindow(shownProjectId);

    reportCount("pr8 change naming another project", {
      workspaceRefreshes: otherChanged.workspaceRefreshes,
      pageReloads: otherChanged.pageReloads,
      pagesKept: otherChanged.pagesKept,
    });
    reportCount("pr8 change naming the shown project", {
      workspaceRefreshes: shownChanged.workspaceRefreshes,
      pageReloads: shownChanged.pageReloads,
      pagesKept: shownChanged.pagesKept,
    });
    const samplesMs = [otherChanged.elapsedMs, shownChanged.elapsedMs];
    reportTiming({ label: "pr8 refresh after the quiet period", medianMs: median(samplesMs), samplesMs }, { runs: samplesMs.length });

    expect(otherChanged).toMatchObject({ workspaceRefreshes: 0, pageReloads: 0, pagesKept: PAGES });
    expect(shownChanged).toMatchObject({
      workspaceRefreshes: SHOWN_WORKSPACE_REFRESHES,
      pageReloads: SHOWN_PAGE_RELOADS,
      pagesKept: PAGES,
    });
    expect(counting.unhandled()).toEqual([]);
  });
});
