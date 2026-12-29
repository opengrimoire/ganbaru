import { Temporal } from "@js-temporal/polyfill";
import type { CalendarEvent, EventColor } from "$lib/calendar/types";
import {
  projectDefaultIdleTimeoutMinutes,
  projectDefaultPomodoroConfig,
  type ProjectGlobalIdleDefaults,
} from "$lib/projects/default-pomodoro";
import type { EventDefaultValues, Project } from "$lib/projects/types";

export interface ProjectScheduleStart {
  date: string;
  time: string;
}

export interface ProjectScheduleWindow {
  start: string;
  end: string;
}

export interface EventCreateDefaultsInput {
  defaults: EventDefaultValues;
  start: string;
  end: string;
  allDay?: boolean;
  /** Whether the user drew the time range, which the default duration and the all-day default then leave alone. */
  keepRange?: boolean;
  globalIdleDefaults: ProjectGlobalIdleDefaults;
}

/** The fields of a new event that its place's defaults decide. */
export type EventCreateDefaults =
  Pick<CalendarEvent, "title" | "start" | "end" | "allDay" | "pomodoroConfig">;

export interface ProjectCalendarCreateDefaultsInput extends Omit<EventCreateDefaultsInput, "defaults" | "keepRange"> {
  project: Project | null | undefined;
  /** The event color the person chose for the project, which wins over the color of its avatar. */
  personalColor?: EventColor;
}

/**
 * Returns the canonical event id used when matching generated recurrence instances.
 */
export function projectCalendarEventRootId(event: Pick<CalendarEvent, "id" | "recurringParentId">): string {
  return event.recurringParentId ?? event.id.split("::")[0] ?? event.id;
}

export function projectDefaultScheduleStart(
  now: Temporal.PlainDateTime = Temporal.Now.plainDateTimeISO(),
  stepMinutes = 15,
): ProjectScheduleStart {
  const safeStep = Number.isFinite(stepMinutes) && stepMinutes > 0 ? Math.round(stepMinutes) : 15;
  const dayStart = now.with({
    hour: 0,
    minute: 0,
    second: 0,
    millisecond: 0,
    microsecond: 0,
    nanosecond: 0,
  });
  const totalMinutes = now.hour * 60 + now.minute;
  const roundedMinutes = Math.ceil(totalMinutes / safeStep) * safeStep;
  const start = dayStart.add({ minutes: roundedMinutes });
  return {
    date: start.toPlainDate().toString(),
    time: projectScheduleTimeLabel(start),
  };
}

export function projectScheduleTimeLabel(value: Temporal.PlainDateTime): string {
  return `${String(value.hour).padStart(2, "0")}:${String(value.minute).padStart(2, "0")}`;
}

export function formatProjectScheduleWindowStart(
  start: Temporal.PlainDateTime,
  durationMinutes: number,
): ProjectScheduleWindow {
  const end = start.add({ minutes: durationMinutes });
  return {
    start: `${start.toPlainDate().toString()} ${projectScheduleTimeLabel(start)}`,
    end: `${end.toPlainDate().toString()} ${projectScheduleTimeLabel(end)}`,
  };
}

export function projectScheduleWindowFor(
  date: string,
  startTime: string,
  durationMinutes: number,
): ProjectScheduleWindow | null {
  const duration = Math.round(Number(durationMinutes));
  if (duration <= 0 || !date || !startTime) return null;
  try {
    return formatProjectScheduleWindowStart(Temporal.PlainDateTime.from(`${date}T${startTime}`), duration);
  } catch {
    return null;
  }
}

/** Builds what saved event defaults give a new event at the chosen time. */
export function eventCreateDefaults(input: EventCreateDefaultsInput): EventCreateDefaults {
  const { defaults, keepRange = false } = input;
  const usesAllDayDefault = !input.allDay && !keepRange && defaults.defaultEventTimeMode === "all_day";
  const allDay = input.allDay || usesAllDayDefault;
  let start = input.start;
  let end = input.end;
  if (usesAllDayDefault) {
    const startDate = input.start.split(" ")[0] ?? "";
    if (startDate) {
      start = `${startDate} 00:00`;
      end = `${startDate} 00:00`;
    }
  } else if (!allDay && !keepRange && defaults.defaultEventDurationMinutes !== null) {
    const [startDate = "", startTime = ""] = input.start.split(" ");
    const nextWindow = projectScheduleWindowFor(startDate, startTime, defaults.defaultEventDurationMinutes);
    if (nextWindow) end = nextWindow.end;
  }
  return {
    title: defaults.defaultEventName ?? "",
    start,
    end,
    allDay: allDay || undefined,
    pomodoroConfig: allDay
      ? undefined
      : projectDefaultPomodoroConfig(
        defaults,
        projectDefaultIdleTimeoutMinutes(defaults, input.globalIdleDefaults),
      ),
  };
}

/**
 * Builds calendar event defaults from the selected project's scheduling settings.
 */
export function projectCalendarCreateDefaults(
  input: ProjectCalendarCreateDefaultsInput,
): Partial<CalendarEvent> {
  const { project, personalColor, ...slot } = input;
  if (!project) return {};
  return {
    ...eventCreateDefaults({ ...slot, defaults: project }),
    // A project without a default event name gives its own name.
    title: project.defaultEventName ?? project.name,
    projectId: project.id,
    color: personalColor ?? project.color,
    environmentId: project.workEnvironmentId,
    playlistId: project.focusPlaylistId,
  };
}

export function projectEventDurationMinutes(event: Pick<CalendarEvent, "start" | "end">): number {
  try {
    const start = Temporal.PlainDateTime.from(event.start.replace(" ", "T"));
    const end = Temporal.PlainDateTime.from(event.end.replace(" ", "T"));
    return Math.max(0, Math.round(start.until(end).total({ unit: "minutes" })));
  } catch {
    return 0;
  }
}
