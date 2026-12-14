// @vitest-environment jsdom
/**
 * CA5 (`interaction.md`): opening or editing a Calendar occurrence rebuilds the whole Calendar view model.
 *
 * Mounts the real `MobileApp.svelte` shell (through the bench kit's mobile shell, the row 28 setup), which shows
 * the Calendar in day mode over the bench kit's Calendar fixture, clicks today's "Morning planning" occurrence so the
 * event panel opens, then types into the panel's title field.
 *
 * Counted unit: full view model builds, read from the `buildCount` of every `createCalendarViewModelBuilder` the
 * Calendar created. The module is passed through by `vi.mock` unchanged; the bench only keeps the builders it hands
 * out. A build is the memo miss of `CalendarView.svelte`'s `displayResult`: `visibleEvents` is a new array on every
 * run, so any change the derived chain sees (the panel opening, each title keystroke previewing the edit) misses the
 * memo and rebuilds every column. The fixture answers `calendar_preview_edit` with the fixture window, so each preview
 * that lands rebuilds once more. Today opening the panel costs 2 to 3 full builds and 5 keystrokes cost 5 to 7 (one
 * per keystroke plus the previews that land between them, which depends on timing), so the pins are lower bounds:
 * at least 2 on open and at least one per keystroke. "Done when" (zero column rebuilds on panel open and one per
 * edited occurrence) expects `openBuilds` to be 0 and edits to rebuild only the edited occurrence's column.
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
  return [] as { readonly buildCount: number }[];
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
    const openStarted = performance.now();
    todaysOccurrence().click();
    flushSync();
    const openClickMs = performance.now() - openStarted;
    const field = await titleField(translate("calendar.eventPanel.titlePlaceholder"), shell);
    await waitForQuietIpc(shell.ipc);
    const openBuilds = totalBuilds() - beforeOpen;

    const beforeEdit = totalBuilds();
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
    reportCount("CA5 Calendar view model builds", {
      builders: builders.length, openBuilds, keystrokes: KEYSTROKES, editBuilds,
    });
    reportTiming({ label: "CA5 panel open click", medianMs: openClickMs, samplesMs: [openClickMs] });
    reportTiming({ label: "CA5 title keystroke", medianMs: median(keystrokeMs), samplesMs: keystrokeMs });

    expect(shell.ipc.unhandled()).toEqual([]);
    expect(field.value.endsWith("x".repeat(KEYSTROKES))).toBe(true);
    expect(shell.ipc.counts().calendar_preview_edit ?? 0).toBeGreaterThan(0);
    expect(openBuilds).toBeGreaterThanOrEqual(2);
    expect(editBuilds).toBeGreaterThanOrEqual(KEYSTROKES);
  }, 60_000);
});
