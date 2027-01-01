/**
 * Driver of measured release app runs, loaded only when the native marker plugin defined
 * `window.__GANBARU_BENCHMARK_APP_RUN__` because the process was started for one.
 *
 * It claims the run natively (which checks the launch token, the one-shot request, and that the
 * active vault is a measurement vault), reports the startup marks, then tours every main view,
 * title bar panel, and Settings section through the same store calls and shortcuts a click or key
 * press makes, holds Calendar's next-week key for the planned number of week steps, and opens the
 * planned number of projects, Notes pages, and Chat channels. A reduced tour opens
 * only the four main views, each with its first row, so that another app can make the same one. It
 * can repeat that whole round, to tell memory a cache took once from memory every use adds. After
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
import { getProjects } from "$lib/stores/projects.svelte";
import { firstMarkTime } from "$lib/stores/perf-log.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import { captureBootTimings } from "../sampler";
import type { BootTimings } from "../types";
import {
  appRunTourSteps,
  chatViewLoad,
  notesViewLoad,
  parseAppRunPlan,
  shortcutKeyboardEventInit,
  tourExclusions,
  tourSettingsSections,
  tourViews,
  visitedRows,
  type AppRunPlan,
  type AppRunTour,
  type AppRunTourStep,
  type FinalAppRunPhase,
  type SampledAppRunPhase,
  type ViewLoad,
  type VisitedKind,
} from "./plan";

const BOOT_POLL_MS = 100;

/** Longest wait for the held navigation to reach its planned week steps. */
const HELD_NAVIGATION_TIMEOUT_MS = 120_000;

/** Longest wait for a view that reports its load to leave its loading state before that counts as an error. */
const VIEW_LOAD_TIMEOUT_MS = 60_000;
const VIEW_LOAD_POLL_MS = 50;

/**
 * Title bar panels the tour opens and closes, in title bar order. {@link tourExclusions}
 * names the ones left out.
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

/**
 * Content a round opens inside one view, and how to open it the way a click on its row does.
 * `open` returns the id `shownId` must hold afterwards, or null when the row has nothing to show.
 */
interface VisitedContent {
  kind: VisitedKind;
  view: View;
  rows: () => readonly { id: string; open: () => Promise<string | null> }[];
  shownId: () => string | null;
}

/**
 * Opens one channel of a project as its row in the Chat navigator does: one the user created when
 * there is one, because the default channel of a seeded project holds little.
 */
async function openProjectChannel(projectId: string): Promise<string | null> {
  const chat = getChat();
  await getProjects().selectProject(projectId);
  await chat.syncProjectSelection(projectId);
  const channel = chat.activeChannels.find(({ isDefault }) => !isDefault) ?? chat.activeChannels.at(0);
  if (channel === undefined) return null;
  await chat.selectChannel(channel.id);
  return channel.id;
}

const VISITED_CONTENT: readonly VisitedContent[] = [
  {
    kind: "projects",
    view: "projects",
    rows: () => getProjects().projects.map(({ id }) => ({ id, open: () => getProjects().selectProject(id).then(() => id) })),
    shownId: () => getProjects().selectedProjectId,
  },
  {
    kind: "notes pages",
    view: "notes",
    rows: () => getNotes().navigationPages.map(({ id }) => ({ id, open: () => getNotes().selectPage(id).then(() => id) })),
    shownId: () => getNotes().selectedPageId,
  },
  {
    kind: "chat channels",
    view: "chat",
    rows: () => getProjects().projects.map(({ id }) => ({ id, open: () => openProjectChannel(id) })),
    shownId: () => getChat().selectedChannelId,
  },
];

type ReportDetail = Record<string, unknown>;

interface ReportedPhase {
  phase: SampledAppRunPhase | FinalAppRunPhase;
  atMs: number;
  detail?: ReportDetail;
}

/** Collects phases and writes the whole report natively after each one. */
class AppRunReporter {
  readonly #tour: AppRunTour;
  readonly #phases: ReportedPhase[] = [];
  readonly #steps: TourStepEvidence[] = [];
  readonly #viewErrors: { view: View; error: string }[] = [];

  constructor(tour: AppRunTour) {
    this.#tour = tour;
  }

  async phase(phase: ReportedPhase["phase"], detail?: ReportDetail): Promise<void> {
    this.#phases.push(detail === undefined
      ? { phase, atMs: Math.round(performance.now()) }
      : { phase, atMs: Math.round(performance.now()), detail });
    await invoke("benchmark_app_run_report", {
      report: JSON.stringify({
        phases: this.#phases,
        tourSteps: this.#steps.length,
        steps: this.#steps,
        viewErrors: this.#viewErrors,
        exclusions: tourExclusions(this.#tour),
      }),
    });
  }

  /**
   * Keeps an error a view showed instead of its data. The tour goes on, because the app run script
   * decides whether the run may still count.
   */
  recordViewError(view: View, error: string): void {
    this.#viewErrors.push({ view, error });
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

/**
 * Startup marks with the launch total and the time at which the current week was on the screen,
 * once all are known. The week is drawn after usable paint, so its mark is the last one. It waits
 * without a limit, because the app run script owns the launch limit and stops the process.
 */
async function waitForBootTimings(): Promise<BootTimings & { launchTotalMs: number; weekDrawnAtEpochMs: number }> {
  for (;;) {
    const timings = captureBootTimings();
    const weekDrawnMs = firstMarkTime("boot.week-drawn");
    if (timings.launchTotalMs !== undefined && weekDrawnMs !== undefined) {
      return {
        ...timings,
        launchTotalMs: timings.launchTotalMs,
        weekDrawnAtEpochMs: performance.timeOrigin + weekDrawnMs,
      };
    }
    await wait(BOOT_POLL_MS);
  }
}

function dispatchShortcut(shortcut: string): void {
  window.dispatchEvent(new KeyboardEvent("keydown", shortcutKeyboardEventInit(shortcut, navigator.platform)));
}

/**
 * Waits until the view loaded, and records the error when it shows one or keeps loading.
 *
 * @returns Rows its store holds, or null after an error.
 */
async function waitForView(
  view: View,
  readLoad: () => ViewLoad,
  reporter: AppRunReporter,
  context?: string,
): Promise<number | null> {
  const deadline = performance.now() + VIEW_LOAD_TIMEOUT_MS;
  for (;;) {
    const load = readLoad();
    if (load.phase === "loaded") return load.items;
    if (load.phase === "failed" || performance.now() > deadline) {
      const stuck = load.phase === "loading" && load.waiting !== undefined ? `kept loading (${load.waiting})` : "kept loading";
      const error = load.phase === "failed" ? load.error : stuck;
      reporter.recordViewError(view, context === undefined ? error : `${error} ${context}`);
      return null;
    }
    await wait(VIEW_LOAD_POLL_MS);
  }
}

async function runTourStep(step: AppRunTourStep, plan: AppRunPlan, reporter: AppRunReporter): Promise<TourStepEvidence> {
  const startedAtEpochMs = Date.now();
  const elementsBefore = elementCount();
  let elementsOpen: number;
  let loadedItems: number | null = null;
  if (step.kind === "view") {
    if (!getNavigation().navigate(step.view)) throw new Error(`view ${step.view} did not open`);
    await wait(plan.tourStepMs);
    const readLoad = VIEW_LOADS[step.view];
    if (readLoad) loadedItems = await waitForView(step.view, readLoad, reporter);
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
    ...(loadedItems === null ? {} : { loadedItems }),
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
 * same held-navigation controller a physical key drives. Navigation that stops early, as it does
 * once loading the next week failed, counts as an error of the Calendar view.
 */
async function holdWeekSteps(steps: number, reporter: AppRunReporter): Promise<{ moves: number; skippedTicks: number }> {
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
      const timedOut = new Promise<void>((resolve) => {
        timer = window.setTimeout(() => {
          reporter.recordViewError("calendar", `held navigation stopped at ${moves} of ${steps} week steps`);
          resolve();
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

/**
 * Opens the view and its planned rows one after another, and stops at the first one that fails.
 *
 * @returns How many rows were opened, fewer than planned when the vault holds fewer.
 */
async function visitContent(
  { kind, view, rows, shownId }: VisitedContent,
  plan: AppRunPlan,
  reporter: AppRunReporter,
): Promise<number> {
  if (!getNavigation().navigate(view)) throw new Error(`view ${view} did not open`);
  await wait(plan.tourStepMs);
  const readLoad = VIEW_LOADS[view];
  if (readLoad && await waitForView(view, readLoad, reporter, `before opening ${kind}`) === null) return 0;
  let opened = 0;
  for (const [index, { open }] of visitedRows(rows(), plan.visitedItems).entries()) {
    let id: string | null;
    try {
      id = await open();
    } catch (error) {
      reporter.recordViewError(view, `opening one of the ${kind} failed: ${error instanceof Error ? error.message : String(error)}`);
      return opened;
    }
    await wait(plan.tourStepMs);
    if (readLoad && await waitForView(view, readLoad, reporter, `after opening ${kind} ${index + 1}`) === null) return opened;
    if (id === null) continue;
    if (shownId() !== id) {
      reporter.recordViewError(view, `opening one of the ${kind} did not show it`);
      return opened;
    }
    opened++;
  }
  return opened;
}

/**
 * Opens the first row of `view`, so a view of the reduced tour shows content before its sample.
 *
 * @returns What the checkpoint reports, or nothing for a view without rows of its own.
 */
async function openFirstRow(view: View, plan: AppRunPlan, reporter: AppRunReporter): Promise<ReportDetail | undefined> {
  const content = VISITED_CONTENT.find((candidate) => candidate.view === view);
  return content && { opened: await visitContent(content, { ...plan, visitedItems: 1 }, reporter) };
}

/** Where the first round reports its steps and checkpoints; later rounds only repeat the use. */
interface RoundObserver {
  step?: (evidence: TourStepEvidence) => void;
  checkpoint?: (phase: SampledAppRunPhase, detail?: ReportDetail) => Promise<void>;
}

/** One round of use, starting anywhere and ending on Calendar's current week. */
async function runRound(plan: AppRunPlan, reporter: AppRunReporter, { step: recordStep, checkpoint }: RoundObserver): Promise<void> {
  const views = tourViews(plan.tour, availableAppViews());
  const steps = plan.tour === "full"
    ? appRunTourSteps(views, PANEL_SHORTCUTS, tourSettingsSections(SETTINGS_SECTION_IDS))
    : appRunTourSteps(views, [], []);
  for (const [index, step] of steps.entries()) {
    const evidence = await runTourStep(step, plan, reporter);
    recordStep?.(evidence);
    if (step.kind !== "view" || index >= views.length) continue;
    const opened = plan.tour === "reduced" ? await openFirstRow(step.view, plan, reporter) : undefined;
    await checkpoint?.(`view ${step.view}`, opened);
  }

  await checkpoint?.("calendar-before");
  const held = await holdWeekSteps(plan.calendarWeekSteps, reporter);
  await wait(plan.calendarSettleMs);
  await checkpoint?.("calendar-after", { ...held });
  getCalendarNavHandle().navigate("today");
  await wait(plan.tourStepMs);

  for (const content of VISITED_CONTENT) {
    if (!views.includes(content.view)) continue;
    const visited = await visitContent(content, plan, reporter);
    await checkpoint?.(content.kind, { visited });
  }
  if (!getNavigation().navigate("calendar")) throw new Error("view calendar did not open");
  await wait(plan.tourStepMs);
}

async function runClaimed(plan: AppRunPlan, reporter: AppRunReporter): Promise<void> {
  const sampled = async (phase: SampledAppRunPhase, detail?: ReportDetail): Promise<void> => {
    await reporter.phase(phase, detail);
    await wait(plan.sampleHoldMs);
  };

  const boot = await waitForBootTimings();
  await sampled("launched", {
    launchTotalMs: boot.launchTotalMs,
    weekDrawnAtEpochMs: boot.weekDrawnAtEpochMs,
    marks: boot.marks,
    viewport: { width: innerWidth, height: innerHeight, devicePixelRatio },
  });

  await runRound(plan, reporter, { step: (evidence) => reporter.recordTourStep(evidence), checkpoint: sampled });
  await sampled("toured");
  if (plan.rounds > 1) {
    for (let round = 1; round <= plan.rounds; round++) {
      if (round > 1) await runRound(plan, reporter, {});
      await wait(plan.roundSettleMs);
      await sampled(`round ${round}`);
    }
  }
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
  const reporter = new AppRunReporter(plan.tour);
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
