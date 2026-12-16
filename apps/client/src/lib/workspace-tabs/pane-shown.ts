import { getContext, setContext } from "svelte";

const WORKSPACE_PANE_SHOWN_KEY = Symbol("workspace-pane-shown");

/** Whether the pane a view renders in is on screen; a kept view stays mounted while its pane is hidden. */
export type WorkspacePaneShown = () => boolean;

/** Tells the view rendered below whether its pane is on screen. */
export function provideWorkspacePaneShown(shown: WorkspacePaneShown): void {
  setContext(WORKSPACE_PANE_SHOWN_KEY, shown);
}

/**
 * Returns whether the calling view's pane is on screen. A hidden pane has no layout box, so a view reading it pauses
 * its timers and observers, takes no size measured as zero, and ignores window keys until it shows again. Outside a
 * pane the view is always shown. Call during component initialization.
 */
export function getWorkspacePaneShown(): WorkspacePaneShown {
  return getContext<WorkspacePaneShown | undefined>(WORKSPACE_PANE_SHOWN_KEY) ?? (() => true);
}
