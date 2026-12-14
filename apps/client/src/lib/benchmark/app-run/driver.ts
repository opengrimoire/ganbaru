/**
 * Driver of measured release app runs, loaded only when the native marker plugin defined
 * `window.__GANBARU_BENCHMARK_APP_RUN__` because the process was started for one.
 *
 * It claims the run natively (which checks the launch token, the one-shot request, and that the
 * active vault is a measurement vault), reports the startup marks, then tours every main view,
 * title bar panel, and Settings section through the same store calls and shortcuts a click or key
 * press makes, and holds Calendar's next-week key for the planned number of week steps. After
 * each sampled phase it holds still so the app run script can read process memory, and it reports
 * every phase through `benchmark_app_run_report`. It never selects the benchmark database and
 * never writes data of its own.
 */
import { invoke } from "@tauri-apps/api/core";
import { getCalendarNavHandle } from "$lib/calendar/nav-handle.svelte";
import { NAV_HOLD_DELAY_MS } from "$lib/calendar/held-navigation";
import { availableAppViews, type View } from "$lib/navigation";
import { SETTINGS_SECTION_IDS } from "$lib/settings/types";
import { getChat } from "$lib/stores/chat.svelte";
import { getNavigation } from "$lib/stores/navigation.svelte";
import { getNotes } from "$lib/stores/notes.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import { captureBootTimings } from "../sampler";
import type { BootTimings } from "../types";
import {
  TOUR_EXCLUSIONS,
  appRunTourSteps,
  chatViewLoad,
  notesViewLoad,
  parseAppRunPlan,
  shortcutKeyboardEventInit,
  tourSettingsSections,
  type AppRunPlan,
  type AppRunTourStep,
  type FinalAppRunPhase,
  type SampledAppRunPhase,
  type ViewLoad,
} from "./plan";

/** Longest wait for the startup marks before the run reports a failure. */
const BOOT_TIMEOUT_MS = 120_000;
const BOOT_POLL_MS = 100;

/** Longest wait for the held navigation to reach its planned week steps. */
const HELD_NAVIGATION_TIMEOUT_MS = 120_000;

/** Longest wait for a view that reports its load to leave its loading state. */
const VIEW_LOAD_TIMEOUT_MS = 60_000;
const VIEW_LOAD_POLL_MS = 50;

/**
 * Title bar panels the tour opens and closes, in title bar order. {@link TOUR_EXCLUSIONS} names
 * the ones left out.
 */
const PANEL_SHORTCUTS = [
  TITLE_BAR_SHORTCUTS.quickNotes,
  TITLE_BAR_SHORTCUTS.music,
  TITLE_BAR_SHORTCUTS.notifications,
  TITLE_BAR_SHORTCUTS.diagnostics,
] as const;

/**
 * Element counts around one tour step, so a step that silently did nothing shows up in the
 * report as an unchanged count.
 */
interface TourStepEvidence {
  step: string;
  /** Wall clock start, which lets the script name the step a traced socket call happened in. */
  startedAtEpochMs: number;
  elementsBefore: number;
  elementsOpen: number;
  /** Rows the view's store holds, reported only by views in {@link VIEW_LOADS} once they loaded. */
  loadedItems?: number;
}

/**
 * Views that need the person identity, whose key lives in the operating system's secret store.
 * Without one they mount and show an error, which an element count cannot tell from a loaded view.
 */
const VIEW_LOADS: Readonly<Partial<Record<View, () => ViewLoad>>> = {
  notes: () => notesViewLoad(getNotes()),
  chat: () => chatViewLoad(getChat()),
};

type ReportDetail = Record<string, unknown>;

interface ReportedPhase {
  phase: SampledAppRunPhase | FinalAppRunPhase;
  atMs: number;
  detail?: ReportDetail;
}

/** Collects phases and writes the whole report natively after each one. */
class AppRunReporter {
  readonly #phases: ReportedPhase[] = [];
  readonly #steps: TourStepEvidence[] = [];

  async phase(phase: ReportedPhase["phase"], detail?: ReportDetail): Promise<void> {
    this.#phases.push(detail === undefined
      ? { phase, atMs: Math.round(performance.now()) }
      : { phase, atMs: Math.round(performance.now()), detail });
    await invoke("benchmark_app_run_report", {
      report: JSON.stringify({
        phases: this.#phases,
        tourSteps: this.#steps.length,
        steps: this.#steps,
        exclusions: TOUR_EXCLUSIONS,
      }),
    });
  }

  recordTourStep(evidence: TourStepEvidence): void {
    this.#steps.push(evidence);
  }
}

function elementCount(): number {
  return document.getElementsByTagName("*").length;
}

function tourStepName(step: AppRunTourStep): string {
  if (step.kind === "view") return `view ${step.view}`;
  if (step.kind === "panel") return `panel ${step.shortcut}`;
  return `settings ${step.section}`;
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

/** Startup marks with the launch total, once usable paint and the shell offset are both known. */
async function waitForBootTimings(): Promise<BootTimings & { launchTotalMs: number }> {
  const deadline = performance.now() + BOOT_TIMEOUT_MS;
  for (;;) {
    const timings = captureBootTimings();
    if (timings.launchTotalMs !== undefined && "boot.usable-paint" in timings.marks) {
      return { ...timings, launchTotalMs: timings.launchTotalMs };
    }
    if (performance.now() > deadline) throw new Error("usable paint was not reached");
    await wait(BOOT_POLL_MS);
  }
}

function dispatchShortcut(shortcut: string): void {
  window.dispatchEvent(new KeyboardEvent("keydown", shortcutKeyboardEventInit(shortcut, navigator.platform)));
}

/**
 * Waits until the view loaded.
 *
 * @returns Rows its store holds.
 * @throws Error when the view shows a load error or keeps loading.
 */
async function waitForView(view: View, readLoad: () => ViewLoad): Promise<number> {
  const deadline = performance.now() + VIEW_LOAD_TIMEOUT_MS;
  for (;;) {
    const load = readLoad();
    if (load.phase === "loaded") return load.items;
    if (load.phase === "failed") throw new Error(`view ${view} shows an error: ${load.error}`);
    if (performance.now() > deadline) throw new Error(`view ${view} kept loading`);
    await wait(VIEW_LOAD_POLL_MS);
  }
}

async function runTourStep(step: AppRunTourStep, plan: AppRunPlan): Promise<TourStepEvidence> {
  const startedAtEpochMs = Date.now();
  const elementsBefore = elementCount();
  let elementsOpen: number;
  let loadedItems: number | undefined;
  if (step.kind === "view") {
    if (!getNavigation().navigate(step.view)) throw new Error(`view ${step.view} did not open`);
    await wait(plan.tourStepMs);
    const readLoad = VIEW_LOADS[step.view];
    if (readLoad) loadedItems = await waitForView(step.view, readLoad);
    elementsOpen = elementCount();
  } else if (step.kind === "panel") {
    dispatchShortcut(step.shortcut);
    await wait(plan.tourStepMs);
    elementsOpen = elementCount();
    dispatchShortcut(step.shortcut);
    await wait(plan.tourStepMs);
  } else {
    const launcher = getSettingsLauncher();
    launcher.open(step.section);
    await wait(plan.tourStepMs);
    elementsOpen = elementCount();
    launcher.close();
    await wait(plan.tourStepMs);
  }
  return {
    step: tourStepName(step),
    startedAtEpochMs,
    elementsBefore,
    elementsOpen,
    ...(loadedItems === undefined ? {} : { loadedItems }),
  };
}

function dispatchRightArrow(type: "keydown" | "keyup", repeat = false): void {
  window.dispatchEvent(new KeyboardEvent(type, {
    key: "ArrowRight",
    code: "ArrowRight",
    repeat,
    bubbles: true,
    cancelable: true,
  }));
}

/**
 * Holds the next-week key in Calendar's week view until `steps` week moves landed, through the
 * same held-navigation controller a physical key drives.
 */
async function holdWeekSteps(steps: number): Promise<{ moves: number; skippedTicks: number }> {
  const handle = getCalendarNavHandle();
  if (!handle.available) throw new Error("Calendar view is not mounted");
  handle.setViewMode("week");
  await wait(0);
  let moves = 0;
  let skippedTicks = 0;
  let reached: () => void = () => {};
  const done = new Promise<void>((resolve) => {
    reached = resolve;
  });
  const stopObserving = handle.observeHeldNavigation((event) => {
    if (event.key !== "ArrowRight") return;
    if (event.type === "hold-start" || event.type === "repeat") moves++;
    else if (event.type === "repeat-skip") skippedTicks++;
    if (moves >= steps) reached();
  });
  try {
    if (steps === 0) return { moves, skippedTicks };
    dispatchRightArrow("keydown");
    if (moves === 0) throw new Error("ArrowRight did not start held navigation");
    if (moves < steps) {
      await wait(NAV_HOLD_DELAY_MS);
      dispatchRightArrow("keydown", true);
      let timer = 0;
      const timedOut = new Promise<never>((_, reject) => {
        timer = window.setTimeout(() => {
          reject(new Error(`held navigation stopped at ${moves} of ${steps} week steps`));
        }, HELD_NAVIGATION_TIMEOUT_MS);
      });
      try {
        await Promise.race([done, timedOut]);
      } finally {
        window.clearTimeout(timer);
      }
    }
    return { moves, skippedTicks };
  } finally {
    dispatchRightArrow("keyup");
    stopObserving();
  }
}

async function runClaimed(plan: AppRunPlan, reporter: AppRunReporter): Promise<void> {
  const sampled = async (phase: SampledAppRunPhase, detail?: ReportDetail): Promise<void> => {
    await reporter.phase(phase, detail);
    await wait(plan.sampleHoldMs);
  };

  const boot = await waitForBootTimings();
  await sampled("launched", { launchTotalMs: boot.launchTotalMs, marks: boot.marks });

  const steps = appRunTourSteps(availableAppViews(), PANEL_SHORTCUTS, tourSettingsSections(SETTINGS_SECTION_IDS));
  for (const step of steps) {
    reporter.recordTourStep(await runTourStep(step, plan));
  }

  await sampled("calendar-before");
  const held = await holdWeekSteps(plan.calendarWeekSteps);
  await wait(plan.calendarSettleMs);
  await sampled("calendar-after", { ...held });
  getCalendarNavHandle().navigate("today");
  await wait(plan.tourStepMs);

  await sampled("toured");
  await reporter.phase("idle");
}

/**
 * Claims and runs the measured app run of this process. A refused claim only logs, since the
 * native side already consumed the request; a failure after the claim is reported as a phase.
 */
export async function runAppRun(): Promise<void> {
  let plan: AppRunPlan;
  try {
    plan = parseAppRunPlan(await invoke<unknown>("benchmark_app_run_claim"));
  } catch (error) {
    console.error("app run refused:", error);
    return;
  }
  const reporter = new AppRunReporter();
  try {
    await runClaimed(plan, reporter);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    console.error("app run failed:", error);
    await reporter.phase("failed", { message }).catch((reportError: unknown) => {
      console.error("app run failure report failed:", reportError);
    });
  }
}
