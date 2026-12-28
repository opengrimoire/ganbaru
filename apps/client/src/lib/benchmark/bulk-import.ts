/** Payloads of `calendar_bulk_import` for generated benchmark events. */
import type { CalendarEvent, EventOverride } from "$lib/calendar/types";
import { toDbTime } from "$lib/calendar/db-rows";
import { sanitizeCalendarDescriptionHtml } from "$lib/calendar/description-sanitizer";
import { hasMeetingState } from "$lib/calendar/meeting-state";
import { recurrenceToRrule } from "$lib/calendar/rrule";

/** What `calendar_bulk_import` changed. */
export interface CalendarBulkImportResult {
  added: number;
  updated: number;
  skippedOlder: number;
  warnings: string[];
  applied: { candidateId: string; eventId: string; action: "added" | "updated" }[];
}

/**
 * Builds the payload that imports `events` into one calendar.
 *
 * @param now - Creation and update time of the rows.
 * @param zone - Zone of the wall clocks in `events`.
 * @param newId - Returns the row id for each event in order.
 */
export function buildBulkImportPayload(
  events: CalendarEvent[],
  targetCalendarId: string,
  now: string,
  zone: string,
  newId: () => string,
) {
  return {
    targetCalendarId,
    now,
    preservation: null,
    events: events.map((event) => buildEvent(event, newId(), zone)),
  };
}

function buildEvent(event: CalendarEvent, candidateId: string, zone: string) {
  const guestPermissions = event.guestPermissions;
  return {
    candidateId,
    icalendarComponentId: null,
    title: event.title,
    startTime: toDbTime(event.start, zone, event.allDay),
    endTime: toDbTime(event.end, zone, event.allDay),
    timezone: event.timezone || zone,
    color: event.color ?? null,
    description: sanitizeCalendarDescriptionHtml(event.description ?? ""),
    rrule: event.recurrence ? recurrenceToRrule(event.recurrence) : null,
    notifications: jsonOrNull(event.notifications),
    exceptions: jsonOrNull(event.exceptions),
    repeatUntil: event.recurrence?.end.type === "until" ? event.recurrence.end.date : null,
    allDay: event.allDay ?? false,
    location: event.location ?? "",
    url: event.url ?? "",
    transparency: event.transparency ?? "opaque",
    status: event.status ?? "confirmed",
    sourceUid: event.sourceUid ?? null,
    visibility: event.visibility ?? "public",
    priority: event.priority ?? null,
    categories: jsonOrNull(event.categories),
    geo: jsonOrNull(event.geo),
    sequence: event.sequence ?? 0,
    rdate: jsonOrNull(event.rdate),
    extendedProperties: jsonOrNull(event.extendedProperties),
    organizer: jsonOrNull(event.organizer),
    meetingEnabled: event.meetingEnabled ?? hasMeetingState(event),
    guestCanModify: guestPermissions?.canModify ?? false,
    guestCanInviteOthers: guestPermissions?.canInviteOthers ?? true,
    guestCanSeeOtherGuests: guestPermissions?.canSeeOtherGuests ?? true,
    attendees: (event.attendees ?? []).map((attendee) => ({
      id: attendee.id,
      icalendarComponentId: null,
      icalendarPropertyIndex: null,
      name: attendee.name ?? null,
      email: attendee.email,
      role: attendee.role,
      status: attendee.status,
      rsvp: attendee.rsvp,
    })),
    alarms: (event.alarms ?? []).map((alarm) => ({
      id: alarm.id,
      icalendarComponentId: null,
      action: alarm.action,
      triggerType: alarm.triggerType,
      triggerValue: alarm.triggerValue,
      description: alarm.description ?? null,
    })),
    overrides: (event.overrides ?? []).map((override) => buildOverride(override, zone, event.allDay === true)),
  };
}

function buildOverride(override: EventOverride, zone: string, allDay: boolean) {
  return {
    id: override.id,
    icalendarComponentId: null,
    recurrenceId: override.recurrenceId,
    recurrenceRange: override.recurrenceRange ?? null,
    title: override.title ?? null,
    startTime: override.start ? toDbTime(override.start, zone, allDay) : null,
    endTime: override.end ? toDbTime(override.end, zone, allDay) : null,
    description: typeof override.description === "string"
      ? sanitizeCalendarDescriptionHtml(override.description)
      : null,
    location: override.location ?? null,
    url: override.url ?? null,
    color: override.color ?? null,
    status: override.status ?? null,
    transparency: override.transparency ?? null,
    visibility: override.visibility ?? null,
    extendedProperties: jsonOrNull(override.extendedProperties),
  };
}

/** JSON text of a value, or null for one that holds nothing. */
function jsonOrNull(value: object | undefined): string | null {
  return value === undefined || Object.keys(value).length === 0 ? null : JSON.stringify(value);
}
