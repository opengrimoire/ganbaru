// @vitest-environment jsdom

/**
 * PR5 (`interaction.md`): one task change rebuilds the whole Projects loaded data index.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and one dense project (two tag links, one assignee, one option value, and one
 * dependency per task). The loaded data index module is wrapped by a passthrough mock: its reader and its
 * snapshot-keyed resolver behave as they do in the app, and every time either builds an index the wrapper adds the
 * entries of the built index's maps. Then the real `toggleTaskDone` marks one task done.
 *
 * Counted unit: `indexEntries`, the map entries of every index built from the moment the toggle starts until its
 * page reload settles. The store holds rows in one deep `$state` snapshot and every change replaces it, so each new
 * snapshot identity rebuilds about 60 maps from every loaded row, about 12 entries per loaded task. At the pin one
 * toggle builds the index `TOGGLE_BUILDS` (2) times: once for the optimistic snapshot and once for the snapshot the
 * page reload writes. The entries grow with the loaded rows: `ENTRIES_AT_ONE_PAGE` (2,476, two builds of 1,238 over
 * 100 tasks) with one page loaded and `ENTRIES_AT_FIVE_PAGES` (7,261) with five, where the first build covers all
 * 500 tasks (6,023) and the reload then keeps only the first page (1,238). "Done when" (one task change updates a
 * constant number of map entries) expects both counts to equal the same small constant; flip the inequality to
 * equality and pin the constant. The median full index build is printed, not asserted.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { getProjects } from "$lib/stores/projects.svelte";
import type { ProjectLoadedDataIndex } from "$lib/projects/snapshot/loaded-data-index";
import type * as LoadedDataIndexModule from "$lib/projects/snapshot/loaded-data-index";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { denseProjectsFixture } from "../bench-kit/fixtures/projects";
import { medianTime, reportCount, reportTiming } from "../bench-kit/timer";

const LIST_PAGE_SIZE = 100;
const PAGES = 5;
/** One build for the optimistic snapshot, one for the snapshot the page reload writes. */
const TOGGLE_BUILDS = 2;
/** Two builds over the 100 loaded tasks, 1,238 entries each. */
const ENTRIES_AT_ONE_PAGE = 2_476;
/** 6,023 entries over the 500 loaded tasks, then 1,238 after the reload keeps one page. */
const ENTRIES_AT_FIVE_PAGES = 7_261;

const indexWork = vi.hoisted(() => ({ builds: 0, entries: 0, perBuild: [] as string[] }));

/** Map entries of one built index, summed over its top-level maps. */
function indexEntries(index: ProjectLoadedDataIndex): number {
  let entries = 0;
  for (const value of Object.values(index)) {
    if (value instanceof Map) entries += value.size;
  }
  return entries;
}

vi.mock("$lib/projects/snapshot/loaded-data-index", async (importOriginal) => {
  const actual = await importOriginal<typeof LoadedDataIndexModule>();
  const seen = new WeakSet<object>();
  const record = (index: ProjectLoadedDataIndex) => {
    indexWork.builds += 1;
    indexWork.entries += indexEntries(index);
    indexWork.perBuild.push(`${indexEntries(index)}/${index.source.tasks.length}`);
  };
  return {
    ...actual,
    createProjectLoadedDataIndexReader: (onBuild?: Parameters<typeof actual.createProjectLoadedDataIndexReader>[0]) => {
      let built = false;
      const reader = actual.createProjectLoadedDataIndexReader((source) => {
        built = true;
        onBuild?.(source);
      });
      return {
        read(source: Parameters<typeof reader.read>[0]) {
          const index = reader.read(source);
          if (built) {
            built = false;
            record(index);
          }
          return index;
        },
      };
    },
    projectLoadedDataIndex: (source: Parameters<typeof actual.projectLoadedDataIndex>[0]) => {
      const index = actual.projectLoadedDataIndex(source);
      if (!("source" in source) && !seen.has(source)) {
        seen.add(source);
        record(index);
      }
      return index;
    },
  };
});

describe("PR5: index entries rebuilt by one task change", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
  });

  it("rebuilds every loaded row's entries for one toggle, more with more pages loaded", async () => {
    const fixture = denseProjectsFixture(1, PAGES * LIST_PAGE_SIZE);
    const [projectId] = fixture.projectIds;
    if (!projectId) throw new Error("fixture has no project");
    ipc = installCountingIpc(fixture.handlers());
    const projects = getProjects();
    const viewHost = hostProjectsView(projects);
    host = viewHost;
    await projects.ensureLoaded();
    await viewHost.drain();
    expect(projects.taskViewPage?.tasks).toHaveLength(LIST_PAGE_SIZE);

    const toggle = async (taskIndex: number) => {
      const task = projects.taskById(fixture.taskId(projectId, taskIndex));
      if (!task) throw new Error(`task ${taskIndex} is not loaded`);
      indexWork.builds = 0;
      indexWork.entries = 0;
      indexWork.perBuild = [];
      await projects.toggleTaskDone(task);
      await viewHost.drain();
      expect(projects.taskById(task.id)?.statusId).toBe(projects.doneStatus(projectId)?.id);
      return { builds: indexWork.builds, entries: indexWork.entries, perBuild: indexWork.perBuild.join(" "), pageTasks: projects.taskViewPage?.tasks.length ?? 0 };
    };

    const atOnePage = await toggle(10);
    for (let page = 1; page < PAGES; page += 1) {
      viewHost.taskQuery.loadNextList(viewHost.selectedTaskIds);
      await viewHost.drain();
    }
    expect(projects.taskViewPage?.tasks).toHaveLength(PAGES * LIST_PAGE_SIZE);
    const snapshot = projects.snapshot;
    const atFivePages = await toggle(20);

    const actual = await vi.importActual<typeof LoadedDataIndexModule>("$lib/projects/snapshot/loaded-data-index");
    const timing = await medianTime(`pr5 index build at ${PAGES} pages`, () => actual.buildProjectLoadedDataIndex(snapshot));
    reportCount("pr5 index entries per toggle", {
      buildsAtOnePage: atOnePage.builds,
      entriesAtOnePage: atOnePage.entries,
      buildsAtFivePages: atFivePages.builds,
      entriesAtFivePages: atFivePages.entries,
      perBuildAtOnePage: atOnePage.perBuild,
      perBuildAtFivePages: atFivePages.perBuild,
      pageTasksAfter: atFivePages.pageTasks,
      ratio: (atFivePages.entries / atOnePage.entries).toFixed(2),
    });
    reportTiming(timing, { tasksHeld: snapshot.tasks.length });

    expect(atOnePage.builds).toBe(TOGGLE_BUILDS);
    expect(atFivePages.builds).toBe(TOGGLE_BUILDS);
    expect(atOnePage.entries).toBe(ENTRIES_AT_ONE_PAGE);
    expect(atFivePages.entries).toBe(ENTRIES_AT_FIVE_PAGES);
    expect(atFivePages.entries).toBeGreaterThan(atOnePage.entries);
    expect(ipc.unhandled()).toEqual([]);
  });
});
