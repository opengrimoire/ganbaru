import { Temporal } from "@js-temporal/polyfill";
import type { DbCalendarEvent } from "$lib/calendar/db-rows";
import type { DbFullEvent } from "$lib/stores/calendar/event-hydration";

/**
 * Deterministic native Calendar windows for count benches.
 *
 * The rows follow the wire shape `loadNativeCalendarWindow` receives from the native window commands (template rows,
 * overrides, attendees, and expanded occurrences), so the real parser and mapper run on them. Occurrences are built
 * only when a window is requested, from the requested dates, so a 12 month notification window costs nothing until a
 * bench asks for it. Nothing reads the clock or a random source.
 *
 * `lib/benchmark/dense.ts` generates event drafts for the seeded benchmark vault, not native occurrences, so it does
 * not fit this boundary.
 */

/** Months the Android Calendar notification window covers, matching its scheduling horizon. */
export const CALENDAR_FIXTURE_MONTHS = 12;

/** One expanded occurrence as the native window commands return it. */
export interface NativeOccurrenceWire {
  template_id: string;
  id: string;
  recurring_parent_id: string | null;
  recurrence_date: string;
  start_time: string;
  end_time: string;
  override_id: string | null;
}

/** The native Calendar window payload as the native window commands return it. */
export interface NativeCalendarWindowWire {
  events: DbCalendarEvent[];
  overrides: never[];
  attendees: never[];
  total_event_count: number | null;
  occurrences: NativeOccurrenceWire[];
  diagnostics: never[];
  omitted_template_count: number;
  shortened_text: never[];
}

/** The window request the Calendar API wrappers send. */
export interface NativeCalendarWindowRequestWire {
  windowStartDate: string;
  windowEndDate: string;
  renderZone: string;
  includeTotalEventCount: boolean;
}

/** A recurring template of the fixture and the days it occurs on. */
interface FixtureSeries {
  id: string;
  title: string;
  rrule: string;
  /** ISO days of the week, Monday is 1. */
  weekdays: readonly number[];
  startTime: string;
  durationMinutes: number;
  /** Reminder offsets in minutes, or null for a series without reminders. */
  notifications: readonly number[] | null;
}

const ALL_DAYS = [1, 2, 3, 4, 5, 6, 7] as const;

const FIXTURE_SERIES: readonly FixtureSeries[] = [
  {
    id: "bench-planning", title: "Morning planning", rrule: "FREQ=DAILY", weekdays: ALL_DAYS,
    startTime: "09:00", durationMinutes: 30, notifications: [10],
  },
  {
    id: "bench-deep-work", title: "Deep work", rrule: "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", weekdays: [1, 2, 3, 4, 5],
    startTime: "10:00", durationMinutes: 120, notifications: [5],
  },
  {
    id: "bench-review", title: "Weekly review", rrule: "FREQ=WEEKLY;BYDAY=FR", weekdays: [5],
    startTime: "16:00", durationMinutes: 60, notifications: [15, 60],
  },
  {
    id: "bench-gym", title: "Gym", rrule: "FREQ=WEEKLY;BYDAY=MO,WE", weekdays: [1, 3],
    startTime: "18:00", durationMinutes: 60, notifications: null,
  },
];

/** Formats a UTC wall time the way native occurrence instants are serialized. */
function instant(date: Temporal.PlainDate, time: Temporal.PlainTime): string {
  return `${date.toPlainDateTime(time).toString({ smallestUnit: "millisecond" })}Z`;
}

/** Builds the template row of one series, anchored on the first day of the window. */
function templateRow(series: FixtureSeries, anchor: Temporal.PlainDate): DbCalendarEvent {
  const start = Temporal.PlainTime.from(series.startTime);
  const end = start.add({ minutes: series.durationMinutes });
  return {
    id: series.id, title: series.title,
    start_time: `${anchor.toPlainDateTime(start).toString({ smallestUnit: "second" })}Z`,
    end_time: `${anchor.toPlainDateTime(end).toString({ smallestUnit: "second" })}Z`,
    timezone: "UTC", calendar_id: "bench-calendar", project_id: null, environment_id: null, playlist_id: null,
    color: null, rrule: series.rrule, notifications: series.notifications ? JSON.stringify(series.notifications) : null,
    exceptions: null, repeat_until: null, all_day: 0, location: "", has_call_link: 0, meeting_enabled: 0,
    transparency: "opaque", status: "confirmed", local_rsvp_status: null, created_at: "2026-01-01T00:00:00Z",
    rdate: null, rhythm_kind: null, rhythm_source: null, preset_key: null, count_focus_duration_minutes: null,
    count_short_break_minutes: null, count_long_break_minutes: null, count_long_break_after_focus_count: null,
    sequence_steps: null, idle_timeout_minutes: null,
  };
}

/**
 * Builds the native Calendar window for one request: four recurring series in UTC, three of them with reminders,
 * expanded over every day from the window start to its end inclusive. A 12 month window holds about 780 occurrences.
 *
 * @param request The window request the Calendar API wrapper sent.
 * @returns The payload in the wire shape of the native window commands.
 */
export function nativeCalendarWindowFixture(request: NativeCalendarWindowRequestWire): NativeCalendarWindowWire {
  const first = Temporal.PlainDate.from(request.windowStartDate);
  const last = Temporal.PlainDate.from(request.windowEndDate);
  const occurrences: NativeOccurrenceWire[] = [];
  for (let day = first; Temporal.PlainDate.compare(day, last) <= 0; day = day.add({ days: 1 })) {
    for (const series of FIXTURE_SERIES) {
      if (!series.weekdays.includes(day.dayOfWeek)) continue;
      const start = Temporal.PlainTime.from(series.startTime);
      occurrences.push({
        template_id: series.id,
        id: `${series.id}::${day.toString()}`,
        recurring_parent_id: series.id,
        recurrence_date: day.toString(),
        start_time: instant(day, start),
        end_time: instant(day, start.add({ minutes: series.durationMinutes })),
        override_id: null,
      });
    }
  }
  return {
    events: FIXTURE_SERIES.map((series) => templateRow(series, first)),
    overrides: [],
    attendees: [],
    total_event_count: request.includeTotalEventCount ? FIXTURE_SERIES.length : null,
    occurrences,
    diagnostics: [],
    omitted_template_count: 0,
    shortened_text: [],
  };
}

/**
 * Reads the window request out of the IPC arguments of a native window command, for use as a bench IPC handler.
 *
 * @param args The arguments the command was invoked with.
 * @returns The fixture window for the requested dates.
 * @throws When the arguments do not hold a window request.
 */
export function nativeCalendarWindowFixtureFromArgs(args: unknown): NativeCalendarWindowWire {
  const request = typeof args === "object" && args !== null && "request" in args ? args.request : undefined;
  if (!isWindowRequest(request)) throw new Error("bench Calendar window command has no window request");
  return nativeCalendarWindowFixture(request);
}

function isWindowRequest(value: unknown): value is NativeCalendarWindowRequestWire {
  if (typeof value !== "object" || value === null) return false;
  const row = value as Record<string, unknown>;
  return typeof row.windowStartDate === "string" && typeof row.windowEndDate === "string"
    && typeof row.renderZone === "string" && typeof row.includeTotalEventCount === "boolean";
}

/**
 * Answers `calendar_load_panel_event` for a series of the fixture, anchored on the first day of the window, as the
 * Calendar panel loads it when an occurrence opens.
 *
 * @param args The arguments the command was invoked with, holding the series id.
 * @returns The series row with its full fields empty and no attendees, or a null event for an unknown id.
 */
export function calendarPanelEventFixtureFromArgs(args: unknown): { event: DbFullEvent | null; attendees: [] } {
  const id = typeof args === "object" && args !== null && "id" in args ? args.id : undefined;
  const series = FIXTURE_SERIES.find((candidate) => candidate.id === id);
  if (!series) return { event: null, attendees: [] };
  return {
    event: {
      ...templateRow(series, Temporal.PlainDate.from("2026-01-01")),
      description: null, url: null, source_uid: null, visibility: "public", priority: null, categories: null,
      geo: null, sequence: 0, extended_properties: null, organizer: null, meeting_enabled: 0, guest_can_modify: 0,
      guest_can_invite_others: 1, guest_can_see_other_guests: 1, icalendar_component_id: null,
      icalendar_preservation_status: null, icalendar_projection_warnings: null, icalendar_raw_jcal: null,
    },
    attendees: [],
  };
}

/**
 * Answers `calendar_list_calendars` with the one visible calendar every fixture series belongs to, so Calendar views
 * show the fixture occurrences; with no calendar listed they hide them.
 *
 * @returns The calendar rows in their wire shape.
 */
export function calendarListFixture(): Record<string, string | number | null>[] {
  return [{
    id: "bench-calendar", name: "Bench", color: "#4f7cff", source: "local", visible: 1, read_only: 0,
    source_url: null, last_synced: null, created_at: "2026-01-01T00:00:00Z", updated_at: "2026-01-01T00:00:00Z",
  }];
}

/**
 * Answers `calendar_preview_edit` for an edit of a fixture occurrence: the edited series in the requested window, with
 * the edited occurrence previewed and its scope resolved as requested. It reviews the edit as a change and does not apply
 * the draft to the returned rows, since the Calendar shows its own draft while the preview is open.
 *
 * @param vaultId The active vault the Calendar reviews edits in, echoed so the review belongs to it.
 * @returns A bench IPC handler that answers with the preview envelope in its wire shape, and throws when the
 *   arguments do not hold an edit of an existing occurrence.
 */
export function calendarPreviewEditFixture(vaultId: string): (args: unknown) => Record<string, unknown> {
  return (args) => calendarPreviewEnvelope(vaultId, args);
}

function calendarPreviewEnvelope(vaultId: string, args: unknown): Record<string, unknown> {
  const request = typeof args === "object" && args !== null && "request" in args ? args.request : undefined;
  if (typeof request !== "object" || request === null) throw new Error("bench Calendar preview has no request");
  const { commandId, edit, window } = request as Record<string, unknown>;
  if (typeof commandId !== "string" || !isWindowRequest(window)) throw new Error("bench Calendar preview request is incomplete");
  const selection = typeof edit === "object" && edit !== null && "selection" in edit ? edit.selection : undefined;
  if (typeof selection !== "object" || selection === null) throw new Error("bench Calendar preview handles edits of occurrences only");
  const { templateId, recurrenceDate, scope } = selection as Record<string, unknown>;
  if (typeof templateId !== "string" || typeof recurrenceDate !== "string") throw new Error("bench Calendar preview selection is incomplete");
  const fullWindow = nativeCalendarWindowFixture(window);
  // The native preview projects only the edited series; the Calendar keeps its own rows for every other one.
  const nativeWindow: NativeCalendarWindowWire = {
    ...fullWindow,
    events: fullWindow.events.filter((event) => event.id === templateId),
    occurrences: fullWindow.occurrences.filter((occurrence) => occurrence.template_id === templateId),
  };
  const occurrenceId = `${templateId}::${recurrenceDate}`;
  const shown = nativeWindow.occurrences.some((occurrence) => occurrence.id === occurrenceId);
  return {
    vaultId,
    vaultGeneration: 1,
    preview: {
      commandId, sourceId: templateId, editedId: templateId, reviewRevision: "0".repeat(64), window: nativeWindow,
      previewedIds: shown ? [occurrenceId] : [], editingId: shown ? occurrenceId : null, changed: true,
      scope: { effectiveScope: scope, selectedStarted: false, selectedHasHistory: false, selectedActive: false },
    },
  };
}
