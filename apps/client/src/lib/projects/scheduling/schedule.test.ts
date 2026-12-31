import { Temporal } from "@js-temporal/polyfill";
import { describe, expect, it } from "vitest";
import { EMPTY_EVENT_DEFAULTS } from "$lib/projects/event-defaults";
import {
  eventCreateDefaults,
  formatProjectScheduleWindowStart,
  projectCalendarCreateDefaults,
  projectCalendarEventRootId,
  projectDefaultScheduleStart,
  projectEventDurationMinutes,
  projectScheduleWindowFor,
} from "./schedule";
import type { Project } from "$lib/projects/types";

function project(overrides: Partial<Project> = {}): Project {
  return {
    id: "project-a",
    groupId: "group-a",
    name: "Launch",
    color: 2,
    orderKey: "1000",
    status: "active",
    defaultEventName: "Deep work",
    defaultEventTimeMode: "timed",
    defaultEventDurationMinutes: 60,
    defaultPomodoroMode: "preset",
    defaultPomodoroPresetKey: "creative",
    defaultIdleSettingsSource: "global",
    defaultIdlePauseEnabled: true,
    defaultIdleThresholdMinutes: 15,
    focusPlaylistId: "playlist-a",
    workEnvironmentId: "environment-a",
    createdAt: "2026-06-21T00:00:00.000Z",
    updatedAt: "2026-06-21T00:00:00.000Z",
    ...overrides,
  };
}

describe("project scheduling helpers", () => {
  it("rounds the default start to the next quarter hour", () => {
    const start = projectDefaultScheduleStart(Temporal.PlainDateTime.from("2026-06-21T10:07"));

    expect(start).toEqual({
      date: "2026-06-21",
      time: "10:15",
    });
  });

  it("rolls the default start into the next day when rounding passes midnight", () => {
    const start = projectDefaultScheduleStart(Temporal.PlainDateTime.from("2026-06-21T23:59"));

    expect(start).toEqual({
      date: "2026-06-22",
      time: "00:00",
    });
  });

  it("formats schedule windows with date rollover", () => {
    const window = formatProjectScheduleWindowStart(
      Temporal.PlainDateTime.from("2026-06-21T23:30"),
      90,
    );

    expect(window).toEqual({
      start: "2026-06-21 23:30",
      end: "2026-06-22 01:00",
    });
  });

  it("rejects invalid schedule windows", () => {
    expect(projectScheduleWindowFor("", "10:00", 30)).toBeNull();
    expect(projectScheduleWindowFor("2026-06-21", "", 30)).toBeNull();
    expect(projectScheduleWindowFor("2026-06-21", "10:00", 0)).toBeNull();
    expect(projectScheduleWindowFor("not-a-date", "10:00", 30)).toBeNull();
    expect(projectScheduleWindowFor("2026-06-21", "not-a-time", 30)).toBeNull();
  });

  it("computes event duration safely", () => {
    expect(projectEventDurationMinutes({
      start: "2026-06-21 09:15",
      end: "2026-06-21 10:45",
    })).toBe(90);
    expect(projectEventDurationMinutes({
      start: "bad",
      end: "2026-06-21 10:45",
    })).toBe(0);
  });

  it("builds timed calendar defaults from project settings", () => {
    expect(projectCalendarCreateDefaults({
      project: project(),
      start: "2026-06-21 09:00",
      end: "2026-06-21 09:30",
      globalIdleDefaults: {
        idlePauseEnabled: true,
        idleThresholdMinutes: 5,
      },
    })).toEqual({
      title: "Deep work",
      start: "2026-06-21 09:00",
      end: "2026-06-21 10:00",
      allDay: undefined,
      projectId: "project-a",
      color: 2,
      environmentId: "environment-a",
      playlistId: "playlist-a",
      pomodoroConfig: {
        rhythm: {
          kind: "count",
          focusDurationMinutes: 25,
          shortBreakMinutes: 5,
          longBreakMinutes: 15,
          longBreakAfterFocusCount: 4,
        },
        rhythmSource: "preset",
        presetKey: "creative",
        idleTimeoutMinutes: 5,
      },
    });
  });

  it("names a new event after a project that has no default event name", () => {
    expect(projectCalendarCreateDefaults({
      project: project({ defaultEventName: null }),
      start: "2026-06-21 09:00",
      end: "2026-06-21 09:30",
      globalIdleDefaults: { idlePauseEnabled: true, idleThresholdMinutes: 5 },
    }).title).toBe("Launch");
  });

  it("builds all-day calendar defaults without Pomodoro config", () => {
    expect(projectCalendarCreateDefaults({
      project: project({
        defaultEventTimeMode: "all_day",
      }),
      start: "2026-06-21 09:00",
      end: "2026-06-21 09:30",
      globalIdleDefaults: {
        idlePauseEnabled: true,
        idleThresholdMinutes: 5,
      },
    })).toMatchObject({
      start: "2026-06-21 00:00",
      end: "2026-06-21 00:00",
      allDay: true,
      pomodoroConfig: undefined,
    });
  });

  it("gives a project event the color the person chose over the color of the project", () => {
    const slot = {
      project: project(),
      start: "2026-06-21 09:00",
      end: "2026-06-21 09:30",
      globalIdleDefaults: { idlePauseEnabled: true, idleThresholdMinutes: 5 },
    };

    expect(projectCalendarCreateDefaults({ ...slot, personalColor: 9 }).color).toBe(9);
    expect(projectCalendarCreateDefaults({ ...slot, personalColor: 0 }).color).toBe(0);
    expect(projectCalendarCreateDefaults({ ...slot, personalColor: undefined }).color).toBe(2);
  });

  describe("event defaults without a project", () => {
    const slot = {
      start: "2026-06-21 09:00",
      end: "2026-06-21 09:20",
      globalIdleDefaults: { idlePauseEnabled: false, idleThresholdMinutes: 5 },
    };

    it("gives a clicked event the default name, duration, and rhythm, and no place", () => {
      const created = eventCreateDefaults({
        ...slot,
        defaults: { ...EMPTY_EVENT_DEFAULTS, defaultEventName: "Errand", defaultEventDurationMinutes: 45, defaultPomodoroMode: "none" },
      });
      expect(created).toEqual({
        title: "Errand", start: slot.start, end: "2026-06-21 09:45", allDay: undefined, pomodoroConfig: undefined,
      });
    });

    it("keeps a drawn range whatever the default duration or time mode is", () => {
      const defaults = { ...EMPTY_EVENT_DEFAULTS, defaultEventName: "Errand", defaultEventDurationMinutes: 45 };
      const range = { start: slot.start, end: slot.end, allDay: undefined, title: "Errand" };
      expect(eventCreateDefaults({ ...slot, defaults, keepRange: true })).toMatchObject(range);
      expect(eventCreateDefaults({ ...slot, defaults: { ...defaults, defaultEventTimeMode: "all_day" }, keepRange: true }))
        .toMatchObject(range);
    });
  });

  it("derives recurrence root ids for project event filtering", () => {
    expect(projectCalendarEventRootId({ id: "event-a::2026-06-21", recurringParentId: undefined })).toBe("event-a");
    expect(projectCalendarEventRootId({ id: "override-a", recurringParentId: "event-a" })).toBe("event-a");
  });
});
