/** The desktop surfaces the stability probe opens, in the order it opens them. */
import { availableAppViews, type View } from "$lib/navigation";
import { SETTINGS_SECTION_IDS } from "$lib/settings/types";
import { getChat } from "$lib/stores/chat.svelte";
import { getNavigation } from "$lib/stores/navigation.svelte";
import { getNotes } from "$lib/stores/notes.svelte";
import { getProjects } from "$lib/stores/projects.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
import { shortcutKeyboardEventInit, tourSettingsSections } from "../app-run/plan";
import type { ProbedSurface } from "./run";

/** Where a main view draws. */
const VIEW_SCOPE = "main.content-panel";

/** The seeded vault's large project, as `benchmark/seeded_vault.rs` names it, which has two channels. */
export const LARGE_PROJECT_ID = "seeded-project-large";

/** Panels and Settings float over the whole window. */
const WINDOW_SCOPE = "body";

export function navigate(view: View): void {
  if (!getNavigation().navigate(view)) throw new Error(`view ${view} did not open`);
}

export function pressShortcut(shortcut: string): void {
  window.dispatchEvent(new KeyboardEvent("keydown", shortcutKeyboardEventInit(shortcut, navigator.platform)));
}

function toggleFocusMenu(): void {
  const button = document.querySelector("button [data-pomodoro-progress-ring]")?.closest("button");
  if (!button) throw new Error("the title bar has no Focus button");
  button.click();
}

/**
 * The row with the smallest id apart from `current`, so every run opens the same one.
 *
 * @throws Error when there is no other row, which means the vault does not hold the seeded content.
 */
export function firstOtherId(rows: readonly { id: string }[], current: string | null, kind: string): string {
  const [first] = rows.map(({ id }) => id).filter((id) => id !== current).sort();
  if (first === undefined) throw new Error(`the vault has no other ${kind} to open`);
  return first;
}

function reportFailure(error: unknown): void {
  console.error("the probe could not open a surface:", error);
}

function openTaskDetail(): void {
  const projects = getProjects();
  const projectId = projects.selectedProjectId;
  if (projectId === null) throw new Error("no project is selected");
  const taskId = firstOtherId(projects.tasks.filter((task) => task.projectId === projectId), null, "task");
  projects.openTask(projectId, taskId).catch(reportFailure);
}

/** Opens two pages, then the first one again; a fresh Notes view has no page open to return to. */
function notesPageSurfaces(): ProbedSurface[] {
  let first: string | null = null;
  const openOther = (): string => {
    const notes = getNotes();
    const pageId = firstOtherId(notes.navigationPages, notes.selectedPageId, "page");
    notes.selectPage(pageId).catch(reportFailure);
    return pageId;
  };
  return [
    { id: "notes-page:first", scope: VIEW_SCOPE, open: () => { first = openOther(); } },
    { id: "notes-page:second", scope: VIEW_SCOPE, open: openOther },
    { id: "notes-page:return", scope: VIEW_SCOPE, open: () => { getNotes().selectPage(first).catch(reportFailure); } },
  ];
}

/** Opens another channel, then the channel that was open before it. */
function chatChannelSurfaces(): ProbedSurface[] {
  let previous: string | null = null;
  return [
    {
      id: "chat-channel:first",
      scope: VIEW_SCOPE,
      open: () => {
        const chat = getChat();
        previous = chat.selectedChannelId;
        const next = firstOtherId(chat.activeChannels, previous, "channel");
        const channel = chat.activeChannels.find(({ id }) => id === next);
        if (channel) chat.selectChannel(channel.id).catch(reportFailure);
      },
    },
    {
      id: "chat-channel:return",
      scope: VIEW_SCOPE,
      open: () => {
        const channel = getChat().activeChannels.find(({ id }) => id === previous);
        if (!channel) throw new Error("no channel was open before");
        getChat().selectChannel(channel.id).catch(reportFailure);
      },
    },
  ];
}

/**
 * Every probed surface after launch. A surface depends on what was opened before it, so a run that
 * samples only some of them still opens the others in this order.
 */
export function desktopSurfaces(): ProbedSurface[] {
  const views = availableAppViews();
  const firstVisits = views
    .filter((view) => view !== getNavigation().current)
    .map((view): ProbedSurface => ({ id: `view:${view}:first`, scope: VIEW_SCOPE, open: () => navigate(view) }));
  const returnVisits = views.flatMap((view): ProbedSurface[] => [
    { id: `view:${view}:return`, scope: VIEW_SCOPE, open: () => navigate(view) },
    ...(view === "projects" ? [
      { id: "project:first", scope: VIEW_SCOPE, open: () => { getProjects().selectProject(LARGE_PROJECT_ID).catch(reportFailure); } },
      { id: "task-detail", scope: WINDOW_SCOPE, open: openTaskDetail },
    ] : []),
    ...(view === "notes" ? notesPageSurfaces() : []),
    ...(view === "chat" ? chatChannelSurfaces() : []),
  ]);
  const panels = Object.entries({
    "quick-notes": TITLE_BAR_SHORTCUTS.quickNotes,
    music: TITLE_BAR_SHORTCUTS.music,
    notifications: TITLE_BAR_SHORTCUTS.notifications,
    diagnostics: TITLE_BAR_SHORTCUTS.diagnostics,
  }).map(([name, shortcut]): ProbedSurface => ({
    id: `panel:${name}`,
    scope: WINDOW_SCOPE,
    open: () => pressShortcut(shortcut),
    close: () => pressShortcut(shortcut),
  }));
  const launcher = getSettingsLauncher();
  const settings = tourSettingsSections(SETTINGS_SECTION_IDS).map((section): ProbedSurface => ({
    id: `settings:${section}`,
    scope: WINDOW_SCOPE,
    open: () => launcher.open(section),
    close: () => launcher.close(),
  }));
  return [
    ...firstVisits,
    ...returnVisits,
    ...panels,
    { id: "panel:focus", scope: WINDOW_SCOPE, open: toggleFocusMenu, close: toggleFocusMenu },
    ...settings,
  ];
}
