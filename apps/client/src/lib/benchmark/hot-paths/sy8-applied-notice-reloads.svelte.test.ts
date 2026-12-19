// @vitest-environment jsdom
/**
 * SY8 (`interaction.md`): every applied sync notice reloads each domain it touches, so a catch-up of many passes
 * reloads a domain once per pass.
 *
 * Mounts the real `MobileApp.svelte` shell (through the bench kit's mobile shell, the row 28 setup) with a small
 * Projects fixture, visits the Projects section once so its store loads and listens, and returns to Calendar. It then
 * sends 10 applied notices through the real sync notice channel the shell subscribed with (`sync_subscribe`), each
 * naming every replicated table of Calendar, Projects, Quick notes, Notes, and Chat, one macrotask apart. The plan
 * names 50 notices; 10 keep the run near 20 seconds, since each notice costs about a second of jsdom work (the
 * Calendar and notification reloads below), and the counts scale linearly (a 50 notice run gave 150 Calendar loads).
 *
 * Counted unit: `calendar_load_native_window` calls during the burst. At the pin each notice loads the Calendar window
 * 3 times (30 for 10), with no coalescing: `initCalendarWindowSync` reloads on every notice that `touchesCalendar`.
 * Each notice also rebuilds the phone's Calendar and Quick notes reminder schedules (4 notification window loads and
 * a Quick notes reminder read per notice), printed in `commands` but not pinned. "Done when" (50 notices give at most
 * two reloads per domain, the first with no delay) expects at most 2 Calendar window loads for the whole burst.
 *
 * Projects reloads (`projects_refresh_workspace`) are printed and not pinned: `refreshFromOtherWindow` in the Projects
 * store already queues one reload behind the one in flight, and its count varied between runs (50 for 50 notices,
 * 0 for 10).
 *
 * Quick notes, Notes, and Chat are not counted: on the phone their stores load only when their page or a project's
 * Notes or Chat view opens, which needs their own fixtures, so the shell has no listener for them during the burst.
 */
import { Channel } from "@tauri-apps/api/core";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createProjectsFixture } from "$lib/benchmark/bench-kit/fixtures/projects";
import { settle } from "$lib/benchmark/bench-kit/ipc";
import { mountMobileShell, waitForQuietIpc, type MobileShell } from "$lib/benchmark/bench-kit/mobile-shell";
import { reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { CALENDAR_SYNC_TABLES } from "$lib/calendar/sync-events";
import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
import { NOTES_SYNC_TABLES } from "$lib/notes/sync-presentation";
import { PROJECTS_SYNC_TABLES } from "$lib/projects/sync-events";
import { QUICK_NOTES_TABLES } from "$lib/quick-notes/window-sync";

vi.hoisted(() => {
  // Builds run with the Android platform injected, so the shell takes its Android paths.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
});

const NOTICES = 10;

/** Every replicated table of the domains the notices touch. */
const APPLIED_TABLES: readonly string[] = [
  ...CALENDAR_SYNC_TABLES,
  ...PROJECTS_SYNC_TABLES,
  ...QUICK_NOTES_TABLES,
  ...NOTES_SYNC_TABLES,
  ...CHAT_SYNC_TABLES,
];

/** The reload command of each domain, as its store issues it after an applied notice. */
const DOMAIN_RELOADS = {
  calendar: "calendar_load_native_window",
  projects: "projects_refresh_workspace",
} as const;

function barButton(place: "calendar" | "projects"): HTMLButtonElement {
  const button = document.querySelector<HTMLButtonElement>(`[data-mobile-bar-item="${place}"]`);
  if (!button) throw new Error(`no bottom bar button for ${place}`);
  return button;
}

describe("SY8 applied notice reloads", () => {
  let shell: MobileShell | null = null;

  afterEach(async () => {
    await shell?.dispose();
    shell = null;
  });

  it("reloads the Calendar window three times per applied notice", async () => {
    const channels: Channel<unknown>[] = [];
    const projects = createProjectsFixture({ projectCount: 3, tasksPerProject: 20, dense: false });
    shell = await mountMobileShell({
      ...projects.handlers(),
      sync_subscribe: (args) => {
        const channel = args?.channel;
        if (channel instanceof Channel) channels.push(channel);
        return null;
      },
    });
    barButton("projects").click();
    await waitForQuietIpc(shell.ipc);
    barButton("calendar").click();
    await waitForQuietIpc(shell.ipc);
    expect(shell.ipc.unhandled()).toEqual([]);
    expect(channels).toHaveLength(1);
    const [channel] = channels;

    shell.ipc.reset();
    const started = performance.now();
    for (let notice = 0; notice < NOTICES; notice += 1) {
      channel.onmessage({ kind: "applied", tables: APPLIED_TABLES });
      await settle(1);
    }
    const sentMs = performance.now() - started;
    await waitForQuietIpc(shell.ipc);
    const counts = shell.ipc.counts();
    const calendarReloads = counts[DOMAIN_RELOADS.calendar] ?? 0;
    const projectsReloads = counts[DOMAIN_RELOADS.projects] ?? 0;
    reportCount("SY8 applied notice reloads", {
      notices: NOTICES,
      calendarReloads,
      projectsReloads,
      commands: Object.entries(counts).map(([command, count]) => `${command}=${count}`).join(", "),
    });
    reportTiming({ label: `SY8 ${NOTICES} notices sent`, medianMs: sentMs, samplesMs: [sentMs] });

    expect(shell.ipc.unhandled()).toEqual([]);
    expect(calendarReloads).toBe(3 * NOTICES);
  }, 60_000);
});
