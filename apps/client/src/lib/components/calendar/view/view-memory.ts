import type { CalendarViewMode } from "$lib/calendar/types";
import { formatDatePart } from "$lib/calendar/utils";
import { activeVaultIdentity } from "$lib/vault/active-vault";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
import type { DayHeaderReturnMode } from "./view-navigation";

/** Where a pane's Calendar was when it was taken down, so a rebuilt one opens there. */
export interface CalendarViewPlace {
  anchorDate: Date;
  viewMode: CalendarViewMode;
  dayHeaderReturnMode: DayHeaderReturnMode;
  /** Minute of the day at the top of the timeline, or -1 before the timeline reported one. */
  scrollMinute: number;
}

interface SavedCalendarViewPlace extends CalendarViewPlace {
  vaultId: string | null;
  /** Whether the anchor was the day it was saved on, so a rebuild on a later day opens on that later day. */
  onToday: boolean;
}

const places = new Map<WorkspacePaneScope, SavedCalendarViewPlace>();

/** Remembers where the pane's main Calendar is, as it is taken down. */
export function rememberCalendarView(scope: WorkspacePaneScope, place: CalendarViewPlace, now = new Date()): void {
  places.set(scope, {
    ...place,
    anchorDate: new Date(place.anchorDate),
    vaultId: activeVaultIdentity(),
    onToday: formatDatePart(place.anchorDate) === formatDatePart(now),
  });
}

/**
 * Returns where the pane's main Calendar was, or null when it has not been shown in this vault, so a first open
 * starts on today. An anchor that was on the day it was saved moves to the current day.
 */
export function recallCalendarView(scope: WorkspacePaneScope, now = new Date()): CalendarViewPlace | null {
  const saved = places.get(scope);
  if (!saved || saved.vaultId !== activeVaultIdentity()) return null;
  return {
    anchorDate: saved.onToday ? new Date(now) : new Date(saved.anchorDate),
    viewMode: saved.viewMode,
    dayHeaderReturnMode: saved.dayHeaderReturnMode,
    scrollMinute: saved.scrollMinute,
  };
}

/** Forgets every remembered Calendar place. */
export function forgetCalendarViews(): void {
  places.clear();
}
