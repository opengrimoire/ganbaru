import { describe, expect, it } from "vitest";
import type { PerfLogEntry } from "$lib/stores/perf-log.svelte";
import { launchTimeRows, type LaunchTimeRow } from "./launch-time";

function marks(times: Record<string, number>): PerfLogEntry[] {
  return Object.entries(times).map(([tag, t]) => ({ tag: `boot.${tag}`, t }));
}

function total(rows: readonly LaunchTimeRow[]): number {
  return rows.reduce((sum, { deltaMs }) => sum + deltaMs, 0);
}

describe("launchTimeRows", () => {
  it("adds up to the time from the process start to the last mark", () => {
    const entries = marks({ "workspace-start": 400, "workspace-ready": 485, "script-start": 500, "app-mount": 800, "usable-paint": 1200 });
    const rows = launchTimeRows(entries, 1300, []);

    expect(rows).toEqual([
      { label: "shell-startup", deltaMs: 1200 },
      { label: "workspace-ready", deltaMs: 85 },
      { label: "script-start", deltaMs: 15 },
      { label: "app-mount", deltaMs: 300 },
      { label: "usable-paint", deltaMs: 400 },
    ]);
    expect(total(rows)).toBe(2000);
  });

  it("leaves out the time that first-use screens waited for the user", () => {
    const entries = marks({ "workspace-start": 60_000, "workspace-ready": 60_200, "script-start": 600_100, "usable-paint": 600_500 });
    // The process started 1000 ms before the page, and the screens stayed from 500 to 600000.
    const rows = launchTimeRows(entries, 601_100, [{ startMs: 500, endMs: 600_000 }]);

    expect(rows).toEqual([
      { label: "shell-startup", deltaMs: 1500 },
      { label: "workspace-ready", deltaMs: 0 },
      { label: "script-start", deltaMs: 100 },
      { label: "usable-paint", deltaMs: 400 },
    ]);
  });

  it("leaves out each pause when a failed opening returns to the screen", () => {
    const entries = marks({ "script-start": 10_000, "usable-paint": 10_300 });
    const rows = launchTimeRows(entries, 10_000, [{ startMs: 1000, endMs: 4000 }, { startMs: 4500, endMs: 9000 }]);

    expect(rows[0]).toEqual({ label: "shell-startup", deltaMs: 2500 });
  });

  it("anchors the rows at the first mark until the process start is known", () => {
    expect(launchTimeRows(marks({ "script-start": 500, "app-mount": 800 }), null, [])).toEqual([
      { label: "app-mount", deltaMs: 300 },
    ]);
  });

  it("ignores interaction marks and marks that carry no information", () => {
    const entries: PerfLogEntry[] = [
      ...marks({ "script-start": 100, "sql-children-done": 150, "rawblocks-set": 151 }),
      { tag: "nav.start", t: 9000 },
      { tag: "boot.first-paint", t: 200 },
    ];
    expect(launchTimeRows(entries, 100, []).map(({ label }) => label)).toEqual(["shell-startup", "sql-children-done", "first-paint"]);
  });

  it("has no rows without boot marks", () => {
    expect(launchTimeRows([], 100, [])).toEqual([]);
  });
});
