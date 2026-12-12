import type { View } from "$lib/navigation";
import type { WorkspacePaneScope } from "./model";

/** A tab shown in the content area and the view that shows it. */
export interface WorkspaceShownPane {
  tabId: string;
  /** The view that shows the tab, or null for a new tab, which shows an empty area. */
  view: View | null;
  /** The set of view stores the view shows through, which tells apart two panes of one view. */
  scope: WorkspacePaneScope;
  /** Whether the view is a project's own Notes or Chat, so it shows beside the projects sidebar. */
  inProject: boolean;
}

/** A tab on screen, by id and kind, or a null kind for a new tab. */
export interface WorkspaceShownTab {
  id: string;
  kind: View | null;
}

/** Where the content area finds what each shown tab shows through. */
export interface WorkspaceShownPaneSources {
  /** The pane scope a shown tab reads its stores from. */
  scopeOf: (tabId: string) => WorkspacePaneScope;
  /** The Notes or Chat view open in the Projects store of a scope, or null for a task view. */
  contentViewIn: (scope: WorkspacePaneScope) => View | null;
}

/** How a tab shows: a project tab shows the Notes or Chat view its own pane's Projects store has open. */
function shownPane(tab: WorkspaceShownTab, sources: WorkspaceShownPaneSources): WorkspaceShownPane {
  const scope = sources.scopeOf(tab.id);
  const contentView = tab.kind === "projects" ? sources.contentViewIn(scope) : null;
  if (tab.kind === null) return { tabId: tab.id, view: null, scope, inProject: false };
  return { tabId: tab.id, view: contentView ?? tab.kind, scope, inProject: contentView !== null };
}

/**
 * The tabs the content area shows in split order, each with the view and stores that show it. One view shows
 * twice only through two sets of stores.
 */
export function workspaceShownPanes(
  active: WorkspaceShownTab,
  partner: WorkspaceShownTab | null,
  partnerFirst: boolean,
  sources: WorkspaceShownPaneSources,
): WorkspaceShownPane[] {
  const shown = shownPane(active, sources);
  if (!partner) return [shown];
  const beside = shownPane(partner, sources);
  if (beside.view !== null && beside.view === shown.view && beside.scope === shown.scope) return [shown];
  return partnerFirst ? [beside, shown] : [shown, beside];
}
