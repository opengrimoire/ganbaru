import { getContext, setContext } from "svelte";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
import { getWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";

const CALENDAR_OVERLAY_KEY = Symbol("calendar-overlay");

/**
 * Which set of Calendar view state a Calendar shows through: its split pane's, or the one of the Calendar modal,
 * which can open over a Calendar tab and must not move that tab's window, zoom, or edits.
 */
export type CalendarViewScope = WorkspacePaneScope | "overlay";

/** Gives the Calendar rendered below the modal's own view state. Call during component initialization. */
export function provideCalendarOverlayScope(): void {
  setContext(CALENDAR_OVERLAY_KEY, true);
}

/** The view state scope of the calling Calendar component. Call during component initialization. */
export function getCalendarViewScope(): CalendarViewScope {
  return getContext<boolean | undefined>(CALENDAR_OVERLAY_KEY) ? "overlay" : getWorkspacePaneScope();
}
