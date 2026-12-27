import type { CalendarEvent, EventSurfaceStatus } from "$lib/calendar/types";
import { eventPlace, eventPlaceId } from "$lib/calendar/event-place";
import { calendarProjectShown, type HiddenCalendarProjects } from "$lib/calendar/project-visibility";
import type { CalendarEditPreview } from "$lib/api/calendar-edit";
import type { EditSessionState } from "$lib/components/calendar/edit-session.svelte";
import type { CreatePreview } from "$lib/components/calendar/edit-session.svelte";
import {
  buildCreateDisplay,
  closedDisplay,
  PENDING_CREATE_ID,
} from "$lib/components/calendar/display-events";
import { getEventSurfaceStatusForIdentity } from "$lib/calendar/utils";
import type { computeViewWindow } from "$lib/calendar/utils";

type ViewWindow = ReturnType<typeof computeViewWindow>;

/**
 * Apply route, calendar, and project visibility to already projected occurrences. An occurrence in `editedIds` stays in
 * view while its project is hidden, so an open draft never vanishes under its panel.
 */
export function visibleCalendarEvents(input: {
  events: CalendarEvent[];
  visibleCalendarIds: ReadonlySet<string>;
  /** Projects left out, or null for a view already scoped to one project. */
  hiddenProjects: HiddenCalendarProjects | null;
  editedIds?: ReadonlySet<string>;
  filter?: (event: CalendarEvent) => boolean;
}): CalendarEvent[] {
  const { hiddenProjects, editedIds, filter } = input;
  return input.events.filter((event) =>
    input.visibleCalendarIds.has(event.calendarId)
    && (!hiddenProjects || calendarProjectShown(hiddenProjects, eventPlaceId(eventPlace(event))) || editedIds?.has(event.id) === true)
    && (!filter || filter(event)));
}

/** Merge native source-family review with cached occurrences and immediate card feedback. */
export function projectCalendarDisplay(input: {
  storeEvents: CalendarEvent[];
  frozenEvents: CalendarEvent[] | null;
  state: EditSessionState;
  createPreview: CreatePreview | null;
  changes: Partial<CalendarEvent>;
  dirty: boolean;
  nativePreview: CalendarEditPreview | null;
  window: ViewWindow;
  suppressEditPreview: boolean;
}) {
  if (input.frozenEvents) return closedDisplay(input.frozenEvents);
  if (input.state.mode === "closed") return closedDisplay(input.storeEvents);
  if (input.state.mode === "create") {
    if (input.nativePreview) {
      const preview = input.nativePreview;
      // A cached native identity proves creation was accepted. Coincident time
      // ranges are unrelated and cannot resolve an uncertain Save.
      if (input.storeEvents.some((event) => (event.recurringParentId ?? event.id) === preview.editedId)) {
        return closedDisplay(input.storeEvents);
      }
      const pendingId = (id: string) => id === preview.editingId
        ? PENDING_CREATE_ID : `${PENDING_CREATE_ID}::${id}`;
      return { events: [...input.storeEvents, ...preview.window.windowEvents.map((event) =>
        ({ ...event, id: pendingId(event.id) }))],
        previewedIds: new Set([...preview.previewedIds].map(pendingId)),
        editingId: preview.editingId ? pendingId(preview.editingId) : undefined };
    }
    return buildCreateDisplay(
      input.storeEvents,
      input.createPreview,
      input.changes,
      input.window,
    );
  }
  if (input.suppressEditPreview) return closedDisplay(input.storeEvents);
  if (input.nativePreview) {
    const preview = input.nativePreview;
    const unrelated = input.storeEvents.filter((event) =>
      (event.recurringParentId ?? event.id) !== preview.sourceId);
    return { events: [...unrelated, ...preview.window.windowEvents],
      previewedIds: new Set(preview.previewedIds), editingId: preview.editingId };
  }
  // Immediate selected-card interaction is presentation. Native review owns series expansion.
  const selectedId = input.state.instanceEvent.id;
  const events = input.storeEvents.map((event) => {
    if (event.id !== selectedId || !input.dirty) return event;
    const overlay = { ...event };
    for (const field of ["title", "start", "end", "color", "allDay"] as const) {
      if (Object.hasOwn(input.changes, field)) Object.assign(overlay, { [field]: input.changes[field] });
    }
    return overlay;
  });
  return { events, previewedIds: new Set([selectedId]), editingId: selectedId };
}

/** Freeze the last visible projection while its durable commit is in flight. */
export function buildCalendarSaveFreeze(events: CalendarEvent[]): CalendarEvent[] {
  return events.map((event) => ({ ...event }));
}

export function projectCalendarSurfaceStatuses(input: {
  events: CalendarEvent[];
  identityByCalendarId: ReadonlyMap<string, string>;
  pendingStatus: EventSurfaceStatus | undefined;
  pendingEventId: string | undefined;
}): CalendarEvent[] {
  return input.events.map((event) => {
    if (input.pendingStatus && event.id === input.pendingEventId) {
      return { ...event, surfaceStatus: input.pendingStatus };
    }
    const status = getEventSurfaceStatusForIdentity(
      event,
      input.identityByCalendarId.get(event.calendarId),
    );
    return status === undefined ? event : { ...event, surfaceStatus: status };
  });
}

/** Whether a value is a plain object literal, the only kind of object compared field by field. */
function isPlainRecord(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/** Deep equality over the plain data an occurrence holds; any other object compares by identity. */
function samePlainData(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, index) => samePlainData(item, b[index]));
  }
  if (!isPlainRecord(a) || !isPlainRecord(b)) return false;
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  return keys.every((key) => Object.hasOwn(b, key) && samePlainData(a[key], b[key]));
}

/**
 * Keep the occurrence objects, their order, and the array itself of the previous projection wherever the next one
 * holds the same content, so the view model and the day columns rebuild only for occurrences that changed.
 * Projections copy and reorder occurrences on every run (surface statuses, native previews that append the edited
 * series), so identity alone would rebuild every column, and order alone would swap tied occurrences.
 * @param previous The array this function returned last time.
 * @param next The freshly projected occurrences.
 * @returns `previous` when nothing changed; otherwise the occurrences of `next`, the ones also in `previous` first in
 * their previous order and with their previous objects where unchanged, then the new ones in `next` order.
 */
export function reuseUnchangedCalendarEvents(previous: readonly CalendarEvent[], next: CalendarEvent[]): CalendarEvent[] {
  const previousIndex = new Map(previous.map((event, index) => [event.id, index]));
  const kept: { event: CalendarEvent; index: number }[] = [];
  const added: CalendarEvent[] = [];
  let identical = previous.length === next.length;
  for (const event of next) {
    const index = previousIndex.get(event.id);
    if (index === undefined) {
      added.push(event);
      identical = false;
      continue;
    }
    const earlier = previous[index];
    const same = samePlainData(earlier, event);
    if (!same) identical = false;
    kept.push({ event: same ? earlier : event, index });
  }
  if (identical && new Set(kept.map((entry) => entry.index)).size === previous.length) return previous as CalendarEvent[];
  kept.sort((a, b) => a.index - b.index);
  return [...kept.map((entry) => entry.event), ...added];
}
