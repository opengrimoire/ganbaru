// @vitest-environment jsdom
/**
 * CA5 (`interaction.md`): opening the panel of a Calendar occurrence rebuilds nothing, and editing it lays out only its
 * day column again.
 *
 * Mounts the real `MobileApp.svelte` shell (through the bench kit's mobile shell, the row 28 setup), which shows
 * the Calendar in day mode over the bench kit's Calendar fixture, clicks today's "Morning planning" occurrence so the
 * event panel opens, then types into the panel's title field.
 *
 * Counted units: full view model builds and day columns laid out again, read from the `buildCount` and
 * `columnBuildCount` of every `createCalendarViewModelBuilder` the Calendar created. The module is passed through by
 * `vi.mock` unchanged; the bench only keeps the builders it hands out. `CalendarView.svelte` keeps `visibleEvents`
 * identity-stable, so the panel opening, which changes no occurrence, misses no memo, and a build keeps the layout of
 * every day whose occurrences kept their identity. Before CA5, opening the panel cost 2 to 3 full builds of every
 * column. The fixture answers `calendar_preview_edit` with the fixture window, so each preview that lands between
 * keystrokes is one more change of the edited occurrence.
 */
import { Temporal } from "@js-temporal/polyfill";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  calendarListFixture,
  calendarPanelEventFixtureFromArgs,
  calendarPreviewEditFixture,
} from "$lib/benchmark/bench-kit/fixtures/calendar";
import { createProjectsFixture } from "$lib/benchmark/bench-kit/fixtures/projects";
import { MOBILE_SHELL_VAULT_ID, mountMobileShell, waitForQuietIpc, type MobileShell } from "$lib/benchmark/bench-kit/mobile-shell";
import { median, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import type { CalendarViewModelBuilder } from "$lib/components/calendar/view/model";

const builders = vi.hoisted(() => {
  // Builds run with the Android platform injected, so the shell takes its Android paths.
  (globalThis as Record<string, unknown>).__GANBARU_BUILD_PLATFORM__ = "android";
  return [] as { readonly buildCount: number; readonly columnBuildCount: number }[];
});

vi.mock("$lib/components/calendar/view/model", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/components/calendar/view/model")>();
  return {
    ...actual,
    createCalendarViewModelBuilder: (): CalendarViewModelBuilder => {
      const builder = actual.createCalendarViewModelBuilder();
      builders.push(builder);
      return builder;
    },
  };
});

const KEYSTROKES = 5;
/** The fixture's daily series, so today always has one occurrence of it. */
const DAILY_SERIES = "bench-planning";

function totalBuilds(): number {
  return builders.reduce((total, builder) => total + builder.buildCount, 0);
}

function totalColumnBuilds(): number {
  return builders.reduce((total, builder) => total + builder.columnBuildCount, 0);
}

/** The block of today's occurrence of the daily series in the shown day. */
function todaysOccurrence(): HTMLElement {
  const id = `${DAILY_SERIES}::${Temporal.Now.plainDateISO().toString()}`;
  const block = document.querySelector<HTMLElement>(`[data-event-id="${id}"]`);
  if (!block) {
    const shown = [...document.querySelectorAll("[data-event-id]")].map((element) => element.getAttribute("data-event-id"));
    throw new Error(`the day view shows no ${id}; it shows ${JSON.stringify(shown)}, main: ${document.querySelector("main")?.innerHTML.slice(0, 600)}`);
  }
  return block;
}

async function titleField(placeholder: string, shell: MobileShell): Promise<HTMLInputElement> {
  const deadline = performance.now() + 5_000;
  for (;;) {
    const field = document.querySelector<HTMLInputElement>(`input[placeholder="${placeholder}"]`);
    if (field && !field.disabled) return field;
    if (performance.now() > deadline) throw new Error(`the event panel never opened: ${JSON.stringify(shell.ipc.counts())}`);
    await waitForQuietIpc(shell.ipc, 100);
  }
}

describe("CA5 Calendar view model builds on panel open and edit", () => {
  let shell: MobileShell | null = null;

  afterEach(async () => {
    await shell?.dispose();
    shell = null;
  });

  it("rebuilds the view model when the panel opens and on each title keystroke", async () => {
    shell = await mountMobileShell({
      ...createProjectsFixture({ projectCount: 1, tasksPerProject: 5, dense: false }).handlers(),
      calendar_list_calendars: calendarListFixture,
      calendar_load_panel_event: calendarPanelEventFixtureFromArgs,
      calendar_preview_edit: calendarPreviewEditFixture(MOBILE_SHELL_VAULT_ID),
      // The event panel reads the playlists and the occurrence's assignments for its Music row.
      music_library_context_assignments: () => [],
      music_library_playlist_summaries: () => [],
    });
    const { translate } = await import("$lib/i18n/translator.svelte");
    expect(builders.length).toBeGreaterThan(0);
    expect(totalBuilds()).toBeGreaterThan(0);

    const beforeOpen = totalBuilds();
    const beforeOpenColumns = totalColumnBuilds();
    const openStarted = performance.now();
    todaysOccurrence().click();
    flushSync();
    const openClickMs = performance.now() - openStarted;
    const field = await titleField(translate("calendar.eventPanel.titlePlaceholder"), shell);
    await waitForQuietIpc(shell.ipc);
    const openBuilds = totalBuilds() - beforeOpen;
    const openColumnBuilds = totalColumnBuilds() - beforeOpenColumns;

    const beforeEdit = totalBuilds();
    const beforeEditColumns = totalColumnBuilds();
    const keystrokeMs: number[] = [];
    for (let key = 0; key < KEYSTROKES; key += 1) {
      const started = performance.now();
      field.value = `${field.value}x`;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
      keystrokeMs.push(performance.now() - started);
    }
    await waitForQuietIpc(shell.ipc);
    const editBuilds = totalBuilds() - beforeEdit;
    const editColumnBuilds = totalColumnBuilds() - beforeEditColumns;
    reportCount("CA5 Calendar view model builds", {
      builders: builders.length, openBuilds, openColumnBuilds, keystrokes: KEYSTROKES, editBuilds, editColumnBuilds,
    });
    reportTiming({ label: "CA5 panel open click", medianMs: openClickMs, samplesMs: [openClickMs] });
    reportTiming({ label: "CA5 title keystroke", medianMs: median(keystrokeMs), samplesMs: keystrokeMs });

    expect(shell.ipc.unhandled()).toEqual([]);
    expect(field.value.endsWith("x".repeat(KEYSTROKES))).toBe(true);
    expect(shell.ipc.counts().calendar_preview_edit ?? 0).toBeGreaterThan(0);
    // Opening the panel changes no occurrence, so nothing is built or laid out again.
    expect({ openBuilds, openColumnBuilds }).toEqual({ openBuilds: 0, openColumnBuilds: 0 });
    // Every edit build lays out only the edited occurrence's column. The fixture's preview returns the stored title,
    // so a preview landing between keystrokes is one more change of the same occurrence.
    expect(editBuilds).toBeGreaterThanOrEqual(KEYSTROKES);
    expect(editColumnBuilds).toBe(editBuilds);
  }, 60_000);
});
