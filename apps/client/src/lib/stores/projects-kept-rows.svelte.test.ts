// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, type CountingIpc, type IpcHandler } from "$lib/benchmark/bench-kit/ipc";
import { denseProjectsFixture, type ProjectsFixture } from "$lib/benchmark/bench-kit/fixtures/projects";
import type { ProjectsViewHost } from "$lib/benchmark/bench-kit/projects-view-host.svelte";
import type { ProjectsStore } from "./projects.svelte";

const PAGE_SIZE = 100;
const TASKS_PER_PROJECT = 250;
const PAGE_READ = "projects_load_task_view";

let ipc: CountingIpc;
let host: ProjectsViewHost;
let projects: ProjectsStore;
let fixture: ProjectsFixture;

/** Start a fresh Projects store over `fixture`, since the store holds one window's state for the whole module. */
beforeEach(async () => {
  vi.resetModules();
  fixture = denseProjectsFixture(8, TASKS_PER_PROJECT);
  ipc = installCountingIpc(fixture.handlers());
  const { getProjects } = await import("./projects.svelte");
  const { hostProjectsView } = await import("$lib/benchmark/bench-kit/projects-view-host.svelte");
  projects = getProjects();
  host = hostProjectsView(projects);
  await projects.ensureLoaded();
  await host.drain();
});

afterEach(() => {
  projects.keepProjectsOpenInTabs(() => []);
  host.dispose();
  ipc.dispose();
});

async function visit(...indexes: number[]): Promise<void> {
  for (const index of indexes) {
    await projects.selectProject(fixture.projectIds[index]);
    await host.drain();
  }
}

function heldTasks(index: number): number {
  return projects.tasksForProject(fixture.projectIds[index]).length;
}

describe("task rows kept between project visits", () => {
  it("shows every page that was loaded when a project comes back, without a read", async () => {
    host.taskQuery.loadNextList([]);
    await host.drain();
    expect(projects.taskViewPage?.tasks).toHaveLength(2 * PAGE_SIZE);
    await visit(1, 2, 3, 4);
    ipc.reset();
    await visit(0);

    expect(ipc.calls(PAGE_READ)).toBe(0);
    expect(projects.taskViewPage?.tasks).toHaveLength(2 * PAGE_SIZE);
    host.taskQuery.loadNextList([]);
    await host.drain();
    expect(projects.taskViewPage?.tasks).toHaveLength(TASKS_PER_PROJECT);
  });

  it("drops the sixth project's rows but not its structure", async () => {
    const [first] = fixture.projectIds;
    const before = {
      statuses: projects.statusesForProject(first), sections: projects.sectionsForProject(first),
      views: projects.viewsForProject(first),
    };
    await visit(1, 2, 3, 4);
    expect(heldTasks(0)).toBe(PAGE_SIZE);
    await visit(5);

    expect(heldTasks(0)).toBe(0);
    expect(projects.isProjectDataLoaded(first)).toBe(true);
    expect(projects.statusesForProject(first)).toEqual(before.statuses);
    expect(projects.sectionsForProject(first)).toEqual(before.sections);
    expect(projects.viewsForProject(first)).toEqual(before.views);
  });

  it("keeps projects that a tab holds however many others are shown", async () => {
    projects.keepProjectsOpenInTabs(() => [fixture.projectIds[0] ?? ""]);
    await visit(1, 2, 3, 4, 5, 6, 7);
    expect([0, 1, 2, 3].map(heldTasks)).toEqual([PAGE_SIZE, 0, 0, PAGE_SIZE]);

    ipc.reset();
    await visit(0);
    expect(ipc.calls(PAGE_READ)).toBe(0);
  });

  it("keeps every project while a command is in flight and drops them once it settles", async () => {
    const answer = fixture.handlers().projects_apply_task_bulk as IpcHandler;
    let commit = (): void => undefined;
    ipc.handle("projects_apply_task_bulk", (args) => new Promise((resolve) => {
      commit = () => resolve(answer(args));
    }));
    const task = projects.taskById(fixture.taskId(fixture.projectIds[0] ?? "", 0));
    if (!task) throw new Error("the first project's first task is not loaded");
    const toggle = projects.toggleTaskDone(task);
    await visit(1, 2, 3, 4, 5, 6);
    expect(heldTasks(0)).toBe(PAGE_SIZE);

    commit();
    await toggle;
    await host.drain();
    expect(heldTasks(0)).toBe(0);
  });

  it("reads a kept project again after a change to it, and only then", async () => {
    const task = projects.taskById(fixture.taskId(fixture.projectIds[0] ?? "", 0));
    if (!task) throw new Error("the first project's first task is not loaded");
    await visit(1, 2);
    await projects.toggleTaskDone(task);
    await host.drain();
    ipc.reset();
    await visit(1);
    expect(ipc.calls(PAGE_READ)).toBe(0);
    await visit(0);
    expect(ipc.calls(PAGE_READ)).toBe(1);
  });

  it("reads a kept project again after Calendar data changed, since tasks show their linked events", async () => {
    await visit(1);
    const { notifyCalendarDataChanged } = await import("$lib/calendar/changes");
    notifyCalendarDataChanged();
    ipc.reset();
    await visit(0);
    expect(ipc.calls(PAGE_READ)).toBe(1);
  });
});
