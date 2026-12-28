import { invoke } from "@tauri-apps/api/core";
import type { Calendar } from "$lib/calendar/types";
import { calendarDisplayName } from "$lib/calendar/display";
import { dbUrl } from "$lib/api/db";
import { localTimezone } from "./event-payloads";
import { hydrateFullEvent } from "./event-hydration";
import { parseCalendarExportSnapshot } from "./export-snapshot";

export async function exportCalendarAsIcs(
  calendar: Calendar,
): Promise<string> {
  const renderZone = localTimezone();
  const response = await invoke<unknown>("calendar_load_export_snapshot", {
    dbUrl: dbUrl(),
    calendarId: calendar.id,
  });
  const snapshot = parseCalendarExportSnapshot(response, calendar.id);
  const calendarEvents = snapshot.events.map((rows) => {
    const event = hydrateFullEvent(rows, renderZone);
    if (!event) throw new Error("Missing Calendar export event");
    return event;
  });
  const currentCalendar = {
    ...calendar,
    ...snapshot.calendar,
    sourceUrl: snapshot.calendar.source_url ?? undefined,
  };
  if (snapshot.metadata.mixed_methods) {
    console.warn(
      "iCalendar export used METHOD:PUBLISH because this calendar contains mixed preserved METHOD values.",
    );
  }
  const { serializeCalendarToIcs } = await import("$lib/calendar/ics/serializer");
  return serializeCalendarToIcs(
    { ...currentCalendar, name: calendarDisplayName(currentCalendar) },
    calendarEvents,
    renderZone,
    snapshot.timezones,
    snapshot.passthrough_components,
    snapshot.metadata.method ?? undefined,
  );
}
