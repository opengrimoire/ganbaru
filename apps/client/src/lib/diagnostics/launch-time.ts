/**
 * Launch timeline for the performance popover: what the app took from the process start to a usable window, without the
 * time that first-use screens waited for the user.
 */
import type { LaunchPause, PerfLogEntry } from "$lib/stores/perf-log.svelte";

export interface LaunchTimeRow {
  /** Name of the milestone, without the `boot.` prefix of its mark. */
  label: string;
  /** Launch time spent to reach the milestone from the one before it. */
  deltaMs: number;
}

/** Marks that say nothing to a reader, because they follow another one immediately. */
const HIDDEN_BOOT_TAGS: ReadonlySet<string> = new Set(["boot.rawblocks-set", "boot.week-drawn"]);

/** Length of a span without the time that it waited for the user. A pause without an end lasts to the end of the span. */
export function launchElapsedMs(startMs: number, endMs: number, pauses: readonly LaunchPause[]): number {
  const waitedMs = pauses.reduce((sum, pause) => {
    const overlap = Math.min(endMs, pause.endMs ?? endMs) - Math.max(startMs, pause.startMs);
    return sum + Math.max(0, overlap);
  }, 0);
  return Math.max(0, endMs - startMs - waitedMs);
}

/**
 * One row per boot mark, each with the time since the row before it, so the rows add up to the launch time.
 *
 * The first row, `shell-startup`, reaches from the process start to the first mark. The process start is known from
 * `shellStartupMs`, the time from it to `boot.script-start`. Until that time is known, the first mark only anchors the
 * other rows.
 */
export function launchTimeRows(
  entries: readonly PerfLogEntry[],
  shellStartupMs: number | null,
  pauses: readonly LaunchPause[],
): LaunchTimeRow[] {
  const marks = entries.filter(({ tag }) => tag.startsWith("boot.") && !HIDDEN_BOOT_TAGS.has(tag));
  const first = marks[0];
  if (!first) return [];
  const scriptStart = marks.find(({ tag }) => tag === "boot.script-start") ?? first;

  const rows: LaunchTimeRow[] = [];
  function addRow(label: string, startMs: number, endMs: number): void {
    rows.push({ label, deltaMs: Math.round(launchElapsedMs(startMs, endMs, pauses) * 10) / 10 });
  }

  if (shellStartupMs !== null) addRow("shell-startup", scriptStart.t - shellStartupMs, first.t);
  for (let index = 1; index < marks.length; index += 1) {
    addRow(marks[index].tag.replace(/^boot\./, ""), marks[index - 1].t, marks[index].t);
  }
  return rows;
}
