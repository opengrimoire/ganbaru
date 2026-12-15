// @vitest-environment jsdom
/**
 * MO3 (`interaction.md`): switching places with the phone's bottom bar rebuilds the place switched back to.
 *
 * Mounts the real `MobileApp.svelte` shell (through the bench kit's mobile shell, the row 28 setup) with a small
 * Projects fixture, so the Projects section shows its view and not the first project screen. It then switches with
 * the real bottom bar buttons, Calendar to Projects and back, three times, and the same from Projects.
 *
 * Counted units, per switch back:
 *
 * - `rebuilds`: the switches back after which the place's root element is no longer the one shown before it left.
 *   `MobileApp.svelte` shows Calendar, Projects, Notes, and Chat through one `{#if}` chain on the section and the
 *   workspace surface, so leaving a place destroys its view and coming back mounts a new one.
 * - The IPC calls the new view issues on mount, such as the Calendar window load.
 *
 * At the pin all 3 switches back to Calendar and all 3 to Projects rebuild. A Calendar return issues no window load
 * (the window store outlives the view and keeps its window), so its cost is the remount alone. A Projects return
 * restores the open project's task page from the kept rows of shown and recent projects, so it issues no
 * `projects_load_task_view` either. "Done when" (zero rebuilds on a
 * switch back) expects 0 rebuilds and no `projects_load_task_view` on return. Notes and Chat
 * share the same chain but are reached through a project tab's view switcher, not the bottom bar, so they are left
 * out here. The printed time is the synchronous part of a switch back: the click and the flush that mounts the view.
 */
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createProjectsFixture } from "$lib/benchmark/bench-kit/fixtures/projects";
import { mountMobileShell, waitForQuietIpc, type MobileShell } from "$lib/benchmark/bench-kit/mobile-shell";
import { median, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";

vi.hoisted(() => {
  // Builds run with the Android platform injected, so the shell takes its Android paths.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
});

const ROUND_TRIPS = 3;

type BarPlace = "calendar" | "projects";

/** The root element of the place the shell shows now. */
function shownPlaceRoot(): Element {
  const root = document.querySelector("main > div > *");
  if (!root) throw new Error("the shell shows no place");
  return root;
}

function barButton(place: BarPlace): HTMLButtonElement {
  const button = document.querySelector<HTMLButtonElement>(`[data-mobile-bar-item="${place}"]`);
  if (!button) throw new Error(`no bottom bar button for ${place}`);
  return button;
}

/** Click a bottom bar button and flush the shell's update, returning how long that took in milliseconds. */
function switchTo(place: BarPlace): number {
  const started = performance.now();
  barButton(place).click();
  flushSync();
  return performance.now() - started;
}

interface SwitchBackWork {
  rebuilds: number;
  reloadCalls: number;
  commands: string[];
  samplesMs: number[];
}

/** Leave `place` for `other` and come back `ROUND_TRIPS` times, counting what each return rebuilt and loaded. */
async function switchBackWork(shell: MobileShell, place: BarPlace, other: BarPlace): Promise<SwitchBackWork> {
  const work: SwitchBackWork = { rebuilds: 0, reloadCalls: 0, commands: [], samplesMs: [] };
  switchTo(place);
  await waitForQuietIpc(shell.ipc);
  for (let trip = 0; trip < ROUND_TRIPS; trip += 1) {
    const before = shownPlaceRoot();
    switchTo(other);
    await waitForQuietIpc(shell.ipc);
    shell.ipc.reset();
    work.samplesMs.push(switchTo(place));
    await waitForQuietIpc(shell.ipc);
    if (!before.isConnected || shownPlaceRoot() !== before) work.rebuilds += 1;
    const calls = shell.ipc.log().map((call) => call.command);
    work.reloadCalls += calls.length;
    work.commands.push(...calls);
  }
  expect(shell.ipc.unhandled()).toEqual([]);
  return work;
}

/** Each command's call count, as `command=count` joined for a report line. */
function tally(commands: readonly string[]): string {
  const counts = new Map<string, number>();
  for (const command of commands) counts.set(command, (counts.get(command) ?? 0) + 1);
  return [...counts].map(([command, count]) => `${command}=${count}`).join(", ");
}

describe("MO3 bottom bar switch back", () => {
  let shell: MobileShell | null = null;

  afterEach(async () => {
    await shell?.dispose();
    shell = null;
  });

  it("rebuilds Calendar and Projects on every switch back", async () => {
    const projects = createProjectsFixture({ projectCount: 3, tasksPerProject: 20, dense: false });
    shell = await mountMobileShell(projects.handlers());
    expect(shell.ipc.unhandled()).toEqual([]);

    const calendar = await switchBackWork(shell, "calendar", "projects");
    const projectsWork = await switchBackWork(shell, "projects", "calendar");
    const calendarLoads = calendar.commands.filter((command) => command === "calendar_load_native_window").length;
    reportCount("MO3 Calendar switch back", {
      trips: ROUND_TRIPS, rebuilds: calendar.rebuilds, calls: calendar.reloadCalls, calendarLoads,
      commands: tally(calendar.commands),
    });
    reportCount("MO3 Projects switch back", {
      trips: ROUND_TRIPS, rebuilds: projectsWork.rebuilds, calls: projectsWork.reloadCalls,
      commands: tally(projectsWork.commands),
    });
    reportTiming({ label: "MO3 Calendar switch back", medianMs: median(calendar.samplesMs), samplesMs: calendar.samplesMs });
    reportTiming({ label: "MO3 Projects switch back", medianMs: median(projectsWork.samplesMs), samplesMs: projectsWork.samplesMs });

    expect(calendar.rebuilds).toBe(ROUND_TRIPS);
    expect(projectsWork.rebuilds).toBe(ROUND_TRIPS);
    expect(calendarLoads).toBe(0);
    expect(projectsWork.commands.filter((command) => command === "projects_load_task_view")).toHaveLength(0);
  }, 60_000);
});
