/**
 * Timed scenarios that only a real window can measure: the seeded vault's largest surfaces, driven
 * the way an input drives them. They write to the launch's own throwaway vault copy.
 */
import { availableAppViews, type View } from "$lib/navigation";
import { getNavigation } from "$lib/stores/navigation.svelte";
import { getNotes } from "$lib/stores/notes.svelte";
import { getProjects } from "$lib/stores/projects.svelte";
import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import { waitForStillness } from "./sampler";
import { summarizeScenario, type ScenarioTimes } from "./scenario-stats";
import { LARGE_PROJECT_ID, navigate, pressShortcut } from "./surfaces";

/** Fixtures of the seeded vault, as `benchmark/seeded_vault.rs` names them. */
const LARGE_PAGE_ID = "5eed0001-0000-4000-8000-000000000000";

const PANEL_TOGGLES = 10;
const TYPED_CHARACTERS = 200;
const TYPED_TEXT = "The quick brown fox jumps over the lazy dog. ";
const SCROLL_FRAMES = 240;
/** Part of the visible height one frame scrolls, about a fast wheel turn. */
const SCROLL_STEP = 0.25;
const TASK_TOGGLES = 10;
const STEP_TIMEOUT_MS = 60_000;

const LIST_SCROLLER = ".project-list-scroll";
const LIST_ROW = `${LIST_SCROLLER} .collection-row`;
const BLOCK_EDITOR = "[contenteditable='true'][role='textbox'][data-notes-block-id]";

/** One scenario and what it returned. */
export type ScenarioResult = { id: string; times: ScenarioTimes } | { id: string; error: string };

interface Scenario {
  id: string;
  /** Brings the window to the state the scenario starts from; not timed. */
  prepare?: () => Promise<void>;
  /** Runs the steps and returns how long each one took. */
  run: () => Promise<number[]>;
}

/** Resolves after the next frame has been handed to the compositor. */
function nextPaint(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
}

async function waitUntil(what: string, done: () => boolean): Promise<void> {
  const deadline = performance.now() + STEP_TIMEOUT_MS;
  while (!done()) {
    if (performance.now() > deadline) throw new Error(`${what} took longer than ${STEP_TIMEOUT_MS} ms`);
    await nextPaint();
  }
}

/** Times one step from its input to the frame that shows `done`. */
async function timed(what: string, input: () => void, done: () => boolean): Promise<number> {
  const startedAt = performance.now();
  input();
  await nextPaint();
  await waitUntil(what, done);
  return performance.now() - startedAt;
}

/** Turns a refused store call into a failed wait instead of an unhandled rejection. */
function watched(call: () => Promise<unknown>): { input: () => void; check: () => void } {
  let failure: Error | null = null;
  return {
    input: () => {
      call().catch((error: unknown) => {
        failure = error instanceof Error ? error : new Error(String(error));
      });
    },
    check: () => {
      if (failure !== null) throw failure;
    },
  };
}

async function timedCall(what: string, call: () => Promise<unknown>, done: () => boolean): Promise<number> {
  const { input, check } = watched(call);
  return timed(what, input, () => {
    check();
    return done();
  });
}

function viewShown(view: View): boolean {
  return getNavigation().current === view && document.querySelector("main.content-panel")?.textContent?.trim() !== "";
}

/** Leaves each view for the next one and comes back, after every view has been opened once. */
function switchViews(): Scenario {
  const views = availableAppViews();
  return {
    id: "switch-views",
    prepare: async () => {
      for (const view of views) {
        navigate(view);
        await waitForStillness("body");
      }
    },
    run: async () => {
      const durations: number[] = [];
      for (const [index, view] of views.entries()) {
        const other = views[(index + 1) % views.length];
        for (const target of [other, view]) {
          durations.push(await timed(`view ${target}`, () => navigate(target), () => viewShown(target)));
          await waitForStillness("body");
        }
      }
      return durations;
    },
  };
}

function elementCount(): number {
  return document.querySelectorAll("*").length;
}

function togglePanel(id: string, shortcut: string): Scenario {
  return {
    id,
    run: async () => {
      const durations: number[] = [];
      for (let toggle = 0; toggle < PANEL_TOGGLES; toggle++) {
        const closedCount = elementCount();
        durations.push(await timed(`opening ${id}`, () => pressShortcut(shortcut), () => elementCount() > closedCount));
        await waitForStillness("body");
        const openCount = elementCount();
        durations.push(await timed(`closing ${id}`, () => pressShortcut(shortcut), () => elementCount() < openCount));
        await waitForStillness("body");
      }
      return durations;
    },
  };
}

const openLargePage: Scenario = {
  id: "open-large-page",
  prepare: async () => {
    navigate("notes");
    await waitUntil("Notes", () => getNotes().loaded);
    await waitForStillness("body");
  },
  run: async () => [await timedCall(
    "the large page",
    () => getNotes().selectPage(LARGE_PAGE_ID),
    () => getNotes().selectedPageId === LARGE_PAGE_ID && document.querySelector(BLOCK_EDITOR) !== null,
  )],
};

function focusFirstTextBlock(): HTMLElement {
  const editor = [...document.querySelectorAll<HTMLElement>(BLOCK_EDITOR)].find(({ textContent }) => textContent.trim() !== "");
  if (!editor) throw new Error("the large page shows no text block");
  editor.focus();
  getSelection()?.selectAllChildren(editor);
  getSelection()?.collapseToEnd();
  return editor;
}

const typeInLargePage: Scenario = {
  id: "type-in-large-page",
  prepare: async () => { await waitForStillness("body"); },
  run: async () => {
    const editor = focusFirstTextBlock();
    const blockId = editor.dataset.notesBlockId ?? "";
    const text = (): string => document.querySelector(`[contenteditable][data-notes-block-id="${CSS.escape(blockId)}"]`)?.textContent ?? "";
    const durations: number[] = [];
    for (let typed = 0; typed < TYPED_CHARACTERS; typed++) {
      const before = text().length;
      // The browser's own editing command raises the beforeinput and input events a key press does.
      const input = (): void => { document.execCommand("insertText", false, TYPED_TEXT[typed % TYPED_TEXT.length]); };
      durations.push(await timed("a typed character", input, () => text().length === before + 1));
    }
    return durations;
  },
};

function largeListReady(): boolean {
  return getProjects().selectedProjectId === LARGE_PROJECT_ID && document.querySelector(LIST_ROW) !== null;
}

const openLargeList: Scenario = {
  id: "open-large-list",
  prepare: async () => {
    navigate("projects");
    await waitUntil("Projects", () => getProjects().projects.length > 0);
    await waitForStillness("body");
  },
  run: async () => [await timedCall("the large List", async () => {
    await getProjects().selectProject(LARGE_PROJECT_ID);
    getProjects().activeView = "list";
  }, largeListReady)],
};

const scrollLargeList: Scenario = {
  id: "scroll-large-list",
  prepare: async () => { await waitForStillness("body"); },
  run: async () => {
    const scroller = document.querySelector<HTMLElement>(LIST_SCROLLER);
    if (!scroller) throw new Error("the List is not shown");
    if (scroller.scrollHeight <= scroller.clientHeight) throw new Error("the List does not scroll");
    const durations: number[] = [];
    for (let frame = 0; frame < SCROLL_FRAMES; frame++) {
      const startedAt = performance.now();
      scroller.scrollTop += scroller.clientHeight * SCROLL_STEP;
      await nextPaint();
      durations.push(performance.now() - startedAt);
    }
    return durations;
  },
};

const toggleTask: Scenario = {
  id: "toggle-task-in-large-list",
  prepare: async () => {
    document.querySelector(LIST_SCROLLER)?.scrollTo({ top: 0 });
    await waitForStillness("body");
  },
  run: async () => {
    const projects = getProjects();
    const statuses = projects.statuses.filter((status) => status.projectId === LARGE_PROJECT_ID && status.deletedAt === undefined);
    const done = statuses.find(({ category }) => category === "done");
    const task = projects.tasks.find(({ projectId, statusId, archivedAt }) =>
      projectId === LARGE_PROJECT_ID && archivedAt === undefined && statuses.some(({ id, category }) => id === statusId && category !== "done"));
    if (!done || !task) throw new Error("the large project has no open task or no done status");
    const open = task.statusId;
    const current = () => projects.tasks.find(({ id }) => id === task.id);
    const durations: number[] = [];
    for (let toggle = 0; toggle < TASK_TOGGLES; toggle++) {
      const statusId = toggle % 2 === 0 ? done.id : open;
      const row = current();
      if (!row) throw new Error("the toggled task is gone");
      durations.push(await timedCall("a task status", () => projects.setTasksStatus([row], statusId), () => current()?.statusId === statusId));
      await waitForStillness("body");
    }
    return durations;
  },
};

function scenarios(): Scenario[] {
  return [
    switchViews(),
    togglePanel("toggle-quick-notes", TITLE_BAR_SHORTCUTS.quickNotes),
    togglePanel("toggle-music", TITLE_BAR_SHORTCUTS.music),
    openLargePage,
    typeInLargePage,
    openLargeList,
    scrollLargeList,
    toggleTask,
  ];
}

async function runScenario({ id, prepare, run }: Scenario): Promise<ScenarioResult> {
  const frameTimes: number[] = [];
  let frameRequest = 0;
  const record = (time: number): void => {
    frameTimes.push(time);
    frameRequest = requestAnimationFrame(record);
  };
  try {
    await prepare?.();
    frameRequest = requestAnimationFrame(record);
    return { id, times: summarizeScenario(await run(), frameTimes) };
  } catch (error) {
    return { id, error: error instanceof Error ? error.message : String(error) };
  } finally {
    cancelAnimationFrame(frameRequest);
  }
}

/** Runs every scenario in order; one that fails is reported and does not stop the others. */
export async function runScenarios(): Promise<ScenarioResult[]> {
  const results: ScenarioResult[] = [];
  for (const scenario of scenarios()) results.push(await runScenario(scenario));
  return results;
}
