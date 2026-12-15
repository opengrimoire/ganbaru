import type { WorkspaceShownPane } from "./shown-panes";

/** A view that left the screen and stays mounted, hidden, under the key it was mounted with. */
export interface KeptPane {
  key: string;
  pane: WorkspaceShownPane;
}

/** What the content area showed and kept after the last change of its shown panes. */
export interface KeptPanesState {
  /** The panes on screen, with their mount keys. */
  shown: readonly KeptPane[];
  /** Hidden mounted views, most recently shown first. */
  kept: readonly KeptPane[];
}

export const EMPTY_KEPT_PANES: KeptPanesState = { shown: [], kept: [] };

/**
 * Decides which views stay mounted and hidden after the shown panes change: the views that just left the screen,
 * then the ones kept before, newest first, up to `limit`. A new tab shows nothing and is never kept, a view shown
 * again leaves the kept list, and a view whose key changed (its scope was reloaded) is dropped, since a reload must
 * mount it anew.
 * @param previous What was shown and kept before the change.
 * @param shown The panes on screen now.
 * @param limit The most hidden views to keep; 0 keeps none.
 * @param keyOf The key a pane's view is mounted under now.
 * @returns The new shown and kept panes.
 */
export function nextKeptPanes(
  previous: KeptPanesState,
  shown: readonly WorkspaceShownPane[],
  limit: number,
  keyOf: (pane: WorkspaceShownPane) => string,
): KeptPanesState {
  const nextShown = shown.map((pane) => ({ key: keyOf(pane), pane }));
  const taken = new Set(nextShown.map((entry) => entry.key));
  const kept: KeptPane[] = [];
  const max = Math.max(0, Math.floor(limit));
  for (const entry of [...previous.shown, ...previous.kept]) {
    if (kept.length >= max) break;
    if (entry.pane.view === null || taken.has(entry.key) || keyOf(entry.pane) !== entry.key) continue;
    taken.add(entry.key);
    kept.push(entry);
  }
  return { shown: nextShown, kept };
}

/**
 * How many main views the desktop content area keeps mounted and hidden. Two covers the common back and forth between
 * the shown view and one or two others, while every kept view holds its whole tree and data in memory for the rest of
 * the session; memory over a long day weighs slightly more than the rare third view rebuilt on return.
 */
export const DESKTOP_KEPT_VIEW_LIMIT: number = 2;
