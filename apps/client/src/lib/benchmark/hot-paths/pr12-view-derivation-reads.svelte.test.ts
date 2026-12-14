// @vitest-environment jsdom

/**
 * PR12 (`interaction.md`): the task view derivation reads every visited project's rows.
 *
 * Drives the real Projects store and the real task query controller, hosted with the effects `ProjectsView.svelte`
 * runs, over the counting IPC mock and 12 dense projects of 50 tasks (two tag links, one assignee, and one option
 * value per task, and a chain of 49 dependencies per project). Each visit is the real `selectProject`, after which the hosted controller loads the
 * project's only page. The controller is handed the real store behind a passthrough view whose task-scoped row
 * collections (`taskTagLinks`, `customFieldValues`, `customFieldOptionValues`, `dependencies`, `eventLinks`) count
 * the entries read from them. The derivation is the controller's own `localView`, read once with the last visited
 * project shown; the hosted effects do not read it, so each read computes it.
 *
 * Counted unit: entries of those collections one `localView` derivation reads. At the pin the derivation scans
 * every loaded row of every visited project, since the store keeps visited projects' pages, `READS_PER_PROJECT`
 * (248) each: `READS_AFTER_SHORT` (744) after 3 visits and `READS_AFTER_LONG` (2,976) after 12, a ratio of 4 for four
 * times the visits while the shown project is the same size. "Done when" (derivation cost is independent of the
 * number of visited projects) expects the ratio to fall to 1, both counts equal to the shown project's 248. The
 * derivation time is printed, not asserted.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getProjects, type ProjectsStore } from "$lib/stores/projects.svelte";
import { installCountingIpc, type CountingIpc } from "../bench-kit/ipc";
import { hostProjectsView, type ProjectsViewHost } from "../bench-kit/projects-view-host.svelte";
import { denseProjectsFixture } from "../bench-kit/fixtures/projects";
import { reportCount, reportTiming } from "../bench-kit/timer";
import { countReads, createWorkCounter, type WorkCounter } from "../bench-kit/work";

const PROJECT_COUNT = 12;
const SHORT_VISITS = 3;
const TASKS_PER_PROJECT = 50;
/**
 * Entries one derivation reads per loaded project: 50 option values, 100 tag links, and the project's 49
 * dependencies read twice.
 */
const READS_PER_PROJECT = 248;
/** Three loaded projects of `READS_PER_PROJECT`. */
const READS_AFTER_SHORT = 744;
/** Twelve loaded projects of `READS_PER_PROJECT`. */
const READS_AFTER_LONG = 2_976;
const VISITS_TIMEOUT_MS = 30_000;

/** Task-scoped row collections the derivation reads straight from the store. */
const COUNTED_COLLECTIONS = new Set<string | symbol>([
  "taskTagLinks",
  "customFieldValues",
  "customFieldOptionValues",
  "dependencies",
  "eventLinks",
]);

/** The store, with reads of the counted collections' entries added to `counter` under the collection's name. */
function countingStore(projects: ProjectsStore, counter: WorkCounter): ProjectsStore {
  return new Proxy(projects, {
    get(target, key) {
      const value: unknown = Reflect.get(target, key, target);
      if (!COUNTED_COLLECTIONS.has(key) || !Array.isArray(value)) return value;
      return countReads(value, String(key), counter);
    },
  });
}

function totalReads(counter: WorkCounter): number {
  return Object.values(counter.counts()).reduce((sum, reads) => sum + reads, 0);
}

describe("PR12: view derivation reads after project visits", () => {
  let ipc: CountingIpc | undefined;
  let host: ProjectsViewHost | undefined;

  afterEach(() => {
    host?.dispose();
    ipc?.dispose();
    host = undefined;
    ipc = undefined;
  });

  it("reads every visited project's rows to derive the shown project's view", async () => {
    const fixture = denseProjectsFixture(PROJECT_COUNT, TASKS_PER_PROJECT);
    ipc = installCountingIpc(fixture.handlers());
    const projects = getProjects();
    const counter = createWorkCounter();
    const viewHost = hostProjectsView(countingStore(projects, counter));
    host = viewHost;
    await projects.ensureLoaded();
    await viewHost.drain();

    const visit = async (projectId: string) => {
      await projects.selectProject(projectId);
      await viewHost.drain();
      expect(projects.taskViewPage?.projectId).toBe(projectId);
      expect(projects.taskViewPage?.tasks).toHaveLength(TASKS_PER_PROJECT);
    };
    const derive = () => {
      counter.reset();
      const started = performance.now();
      const view = viewHost.taskQuery.localView;
      const elapsedMs = performance.now() - started;
      expect(view.tasks).toHaveLength(TASKS_PER_PROJECT);
      return { reads: totalReads(counter), byCollection: counter.counts(), elapsedMs };
    };

    const visited = fixture.projectIds;
    for (const projectId of visited.slice(0, SHORT_VISITS)) await visit(projectId);
    const afterShort = derive();
    for (const projectId of visited.slice(SHORT_VISITS)) await visit(projectId);
    const afterLong = derive();

    reportCount(`pr12 derivation reads after ${SHORT_VISITS} visits`, afterShort.byCollection);
    reportCount(`pr12 derivation reads after ${PROJECT_COUNT} visits`, afterLong.byCollection);
    reportCount("pr12 derivation reads", {
      afterShort: afterShort.reads,
      afterLong: afterLong.reads,
      ratio: (afterLong.reads / afterShort.reads).toFixed(2),
    });
    // A derivation is cached until its inputs change, so each size is timed once, on the read that computes it.
    reportTiming({ label: `pr12 localView after ${SHORT_VISITS} visits`, medianMs: afterShort.elapsedMs, samplesMs: [afterShort.elapsedMs] });
    reportTiming({ label: `pr12 localView after ${PROJECT_COUNT} visits`, medianMs: afterLong.elapsedMs, samplesMs: [afterLong.elapsedMs] });

    expect(afterShort.reads).toBe(READS_AFTER_SHORT);
    expect(afterLong.reads).toBe(READS_AFTER_LONG);
    expect(afterShort.reads).toBe(SHORT_VISITS * READS_PER_PROJECT);
    expect(afterLong.reads).toBe(PROJECT_COUNT * READS_PER_PROJECT);
    expect(ipc.unhandled()).toEqual([]);
  }, VISITS_TIMEOUT_MS);
});
