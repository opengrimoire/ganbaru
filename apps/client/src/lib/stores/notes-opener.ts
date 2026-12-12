import { parseNotesLinkHash, type NotesPageLinkTarget } from "$lib/notes/links/block-link";
import { resolvePlaceOpen } from "$lib/workspace-tabs/place-open";
import { placeOpenContext, runPlaceOpen } from "./place-opener";
import { getProjects } from "./projects.svelte";
import { getWorkspaceTabs } from "./workspace-tabs.svelte";

/**
 * Take the active tab to a note, and to the block or discussion the target names. A project's note opens inside the
 * project's Notes view, and one without a project opens in Notes on its own.
 *
 * @returns Whether the target opened, which it does not when it is missing or the user moved on meanwhile.
 * @throws The failure to read the note's project or to add the project's Notes view.
 */
export async function openNotesTarget(target: NotesPageLinkTarget): Promise<boolean> {
  const tabs = getWorkspaceTabs();
  const tabId = tabs.activeTabId;
  const isCurrent = () => tabs.activeTabId === tabId;
  const { loadNotesPageProjectId } = await import("$lib/api/notes/workspace");
  const [projectId] = await Promise.all([loadNotesPageProjectId(target.pageId), getProjects().ensureLoaded()]);
  if (!isCurrent()) return false;
  const open = resolvePlaceOpen("notes", projectId, { type: "notes-page", id: target.pageId }, placeOpenContext());
  if (!open || !(await runPlaceOpen(open, tabs.navigate, isCurrent))) return false;
  await tabs.whenRestored();
  if (!isCurrent()) return false;
  // Notes loads on first use so a shell that opens links does not carry the Notes workspace.
  const { getNotesWorkspace } = await import("./notes.svelte");
  return getNotesWorkspace(tabs.paneScope(tabId)).openNotesLink(target);
}

/** Open a note like `openNotesTarget` for a gesture that has nowhere to show a failure, which is logged instead. */
export function followNotesTarget(target: NotesPageLinkTarget): void {
  void openNotesTarget(target)
    .then((opened) => {
      if (!opened) console.warn("The linked note was not opened", { pageId: target.pageId });
    })
    .catch((error: unknown) => {
      console.error("Failed to open a note:", error);
    });
}

/**
 * Open the note the window's address names and clear it from the address, so a later mount or reload does not open it
 * again. The shells call this at start and whenever the address changes.
 *
 * @returns Whether the address named a note.
 */
export function followNotesLinkHash(): boolean {
  const target = parseNotesLinkHash(window.location.hash);
  if (!target) return false;
  const url = new URL(window.location.href);
  url.hash = "";
  window.history.replaceState(window.history.state, "", url);
  followNotesTarget(target);
  return true;
}
