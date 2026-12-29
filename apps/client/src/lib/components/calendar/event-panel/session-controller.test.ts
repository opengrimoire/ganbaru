import { describe, expect, it, vi } from "vitest";
import { WINDOW_TEXT_CHARS } from "$lib/calendar/db-rows";
import { NO_EVENT_PLACE } from "$lib/calendar/event-place";
import type { CalendarEvent } from "$lib/calendar/types";
import { savePersonalEventColor } from "$lib/projects/event-default-color";
import { EMPTY_EVENT_DEFAULTS } from "$lib/projects/event-defaults";
import { NO_PROJECT_EVENT_DEFAULTS_ID, type EventDefaults, type Project, type ProjectGroup } from "$lib/projects/types";
import {
  EventPanelSessionController,
  eventPanelHeavyLookupId,
} from "./session-controller.svelte";

function event(id: string, overrides: Partial<CalendarEvent> = {}): CalendarEvent {
  return {
    id,
    title: `Event ${id}`,
    start: "2026-07-12 23:30",
    end: "2026-07-13 00:30",
    timezone: "America/Monterrey",
    calendarId: "calendar-a",
    ...overrides,
  };
}

function project(overrides: Partial<Project> = {}): Project {
  return {
    id: "project-a",
    groupId: "group-a",
    name: "Project",
    orderKey: "a0",
    status: "active",
    defaultEventName: "Project focus",
    defaultEventTimeMode: "timed",
    defaultEventDurationMinutes: 90,
    defaultPomodoroMode: "preset",
    defaultPomodoroPresetKey: "adaptive",
    defaultIdleSettingsSource: "global",
    defaultIdlePauseEnabled: true,
    defaultIdleThresholdMinutes: 3,
    createdAt: "2026-07-12T00:00:00Z",
    updatedAt: "2026-07-12T00:00:00Z",
    ...overrides,
  };
}

function group(overrides: Partial<ProjectGroup> = {}): ProjectGroup {
  return {
    id: "group-1",
    name: "Work",
    color: 3,
    orderKey: "a0",
    collapsed: false,
    createdAt: "2026-07-12T00:00:00Z",
    updatedAt: "2026-07-12T00:00:00Z",
    ...overrides,
  };
}

function controller(
  selectedProject?: Project,
  options: { groups?: ProjectGroup[]; eventDefaults?: EventDefaults[]; mode?: "create" | "edit" } = {},
) {
  const onChange = vi.fn();
  return {
    onChange,
    session: new EventPanelSessionController({
      projects: {
        projects: selectedProject ? [selectedProject] : [],
        eventDefaults: options.eventDefaults ?? [],
        projectById: (id) => id === selectedProject?.id ? selectedProject : undefined,
        groupById: (id) => options.groups?.find((group) => group.id === id),
      },
      controlsDisabled: () => false,
      lockStartControls: () => false,
      timeFormat: () => "24h",
      mode: () => options.mode ?? "create",
      preferences: () => ({ idlePauseEnabled: true, idleThresholdMinutes: 3 }),
      onChange: () => onChange,
    }),
  };
}

describe("EventPanelSessionController", () => {
  it("replaces a shortened window title and location with the full event and blocks their edit until then", () => {
    const shortened = "T".repeat(WINDOW_TEXT_CHARS);
    const opened = event("long", { title: shortened, location: shortened,
      windowTitleShortened: true, windowLocationShortened: true });
    const { session } = controller();
    session.initializeEdit(opened);
    const token = session.beginHeavyLoad(opened.id);
    expect(session.titleEditBlocked).toBe(true);
    expect(session.locationEditBlocked).toBe(true);
    session.completeHeavyLoad(token, event("long", {
      title: `${shortened} and the rest`,
      location: `${shortened} and the place`,
    }));
    expect(session.title).toBe(`${shortened} and the rest`);
    expect(session.location).toBe(`${shortened} and the place`);
    expect(session.titleEditBlocked).toBe(false);
    expect(session.locationEditBlocked).toBe(false);
  });

  it("keeps restored text out of the dirty state of an untouched event", () => {
    const shortened = "T".repeat(WINDOW_TEXT_CHARS);
    const opened = event("long", { title: shortened, windowTitleShortened: true });
    const { session } = controller();
    session.initializeEdit(opened);
    const token = session.beginHeavyLoad(opened.id);
    session.completeHeavyLoad(token, event("long", { title: `${shortened} and the rest` }));
    expect(session.heavyPayload().title).toBe(`${shortened} and the rest`);
    expect(session.heavyPayload()).not.toHaveProperty("location");
  });

  it("does not block a title or location that a window never shortens", () => {
    const whole = "T".repeat(WINDOW_TEXT_CHARS - 1);
    const { session } = controller();
    session.initializeEdit(event("short", { title: whole, location: whole }));
    expect(session.titleEditBlocked).toBe(false);
    expect(session.locationEditBlocked).toBe(false);
  });

  it("blocks only the values the native window reports as shortened, whatever their length", () => {
    const whole = "T".repeat(WINDOW_TEXT_CHARS);
    const { session } = controller();
    session.initializeEdit(event("whole", { title: whole, location: whole }));
    expect(session.titleEditBlocked).toBe(false);
    expect(session.locationEditBlocked).toBe(false);
    session.initializeEdit(event("reported", { title: "Short", windowTitleShortened: true }));
    expect(session.titleEditBlocked).toBe(true);
    expect(session.locationEditBlocked).toBe(false);
  });

  it("takes the current full text when a remote edit changed the start of a shortened value before the late load", () => {
    const stale = "A".repeat(WINDOW_TEXT_CHARS);
    const opened = event("long", { title: stale, location: stale,
      windowTitleShortened: true, windowLocationShortened: true });
    const { session } = controller();
    session.initializeEdit(opened);
    const token = session.beginHeavyLoad(opened.id);
    const remote = event("long", { title: "B".repeat(WINDOW_TEXT_CHARS * 2), location: "C".repeat(WINDOW_TEXT_CHARS * 2) });
    session.completeHeavyLoad(token, remote);
    expect(session.title).toBe(remote.title);
    expect(session.location).toBe(remote.location);
    expect(session.titleEditBlocked).toBe(false);
    expect(session.heavyPayload().title).toBe(remote.title);
  });

  it("keeps a differing occurrence title when the parent event replaces the details", () => {
    const shortened = "T".repeat(WINDOW_TEXT_CHARS);
    const opened = event("instance", { title: shortened, recurringParentId: "parent" });
    const { session } = controller();
    session.initializeEdit(opened);
    const token = session.beginHeavyLoad("parent");
    session.completeHeavyLoad(token, event("parent", { title: "Series title" }));
    expect(session.title).toBe(shortened);
    expect(session.titleEditBlocked).toBe(false);
  });

  it("stays blocked while the full event has not arrived", () => {
    const shortened = "T".repeat(WINDOW_TEXT_CHARS);
    const opened = event("long", { title: shortened, windowTitleShortened: true });
    const { session } = controller();
    session.initializeEdit(opened);
    session.beginHeavyLoad(opened.id);
    expect(session.titleEditBlocked).toBe(true);
    session.initializeCreate({ start: opened.start, end: opened.end }, opened.start, opened.end, false);
    expect(session.titleEditBlocked).toBe(false);
  });

  it("reports a failed full load that leaves a shortened title blocked and recovers on retry", () => {
    const shortened = "T".repeat(WINDOW_TEXT_CHARS);
    const opened = event("instance", { title: shortened, recurringParentId: "parent", windowTitleShortened: true });
    const { session } = controller();
    session.initializeEdit(opened);
    const attempt = session.heavyLoadAttempt;
    const failed = session.beginHeavyLoad("parent");
    expect(session.heavyLoadFailed).toBe(false);

    expect(session.failHeavyLoad(failed)).toBe(true);
    expect(session.heavyLoadFailed).toBe(true);
    expect(session.titleEditBlocked).toBe(true);

    session.retryHeavyLoad();
    expect(session.heavyLoadAttempt).toBe(attempt + 1);
    expect(session.lastFullKey).toBe("");
    const retried = session.beginHeavyLoad("parent");
    expect(session.heavyLoadFailed).toBe(false);
    session.completeHeavyLoad(retried, event("parent", { title: `${shortened} and the rest` }));
    expect(session.title).toBe(`${shortened} and the rest`);
    expect(session.titleEditBlocked).toBe(false);
  });

  it("ignores a failure from a load the panel has moved past", () => {
    const { session } = controller();
    session.initializeEdit(event("opened"));
    const stale = session.beginHeavyLoad("opened");
    session.beginHeavyLoad("next");
    expect(session.failHeavyLoad(stale)).toBe(false);
    expect(session.heavyLoadFailed).toBe(false);
    const current = session.beginHeavyLoad("next");
    session.failHeavyLoad(current);
    session.cancelHeavyLoad();
    expect(session.heavyLoadFailed).toBe(false);
  });

  it("loads recurring occurrence details from the parent identity", () => {
    expect(eventPanelHeavyLookupId(event("instance", { recurringParentId: "parent" }))).toBe("parent");
    expect(eventPanelHeavyLookupId(event("standalone"))).toBe("standalone");
  });

  it("starts initialization exactly once for each session identity", () => {
    const { session } = controller();
    expect(session.beginInitialization("create:1")).toBe(true);
    session.initialized = true;
    expect(session.beginInitialization("create:1")).toBe(false);
    expect(session.initialized).toBe(true);
    expect(session.beginInitialization("create:2")).toBe(true);
    expect(session.initialized).toBe(false);
  });

  it("rejects stale heavy loads and preserves a place changed during hydration", () => {
    const { session } = controller();
    session.initializeEdit(event("opened", { projectId: "initial" }));
    const stale = session.beginHeavyLoad("opened");
    const current = session.beginHeavyLoad("next");

    expect(session.completeHeavyLoad(stale, event("root", { description: "stale" }))).toBe(false);
    session.place = { kind: "group", id: "user-selection" };
    expect(session.completeHeavyLoad(current, event("root", {
      description: "loaded",
      projectId: "server-project",
    }))).toBe(true);
    expect(session.description).toBe("loaded");
    expect(session.place).toEqual({ kind: "group", id: "user-selection" });
  });

  it("applies project defaults across midnight and emits the normalized payload", () => {
    const selectedProject = project();
    const { session, onChange } = controller(selectedProject);
    session.initializeCreate({}, "2026-07-12 23:30", "2026-07-13 00:00", false);

    session.handlePlaceSelect({ kind: "project", id: selectedProject.id });

    expect(session.title).toBe("Project focus");
    expect(session.endDate).toBe("2026-07-13");
    expect(session.endTime).toBe("01:00");
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({
      title: "Project focus",
      projectId: selectedProject.id,
      end: "2026-07-13 01:00",
    }));
  });

  it("leaves Focus off for a new event whose defaults have none, and on where nothing says so", () => {
    const { session } = controller();
    session.initializeCreate({ pomodoroConfig: undefined }, "2026-07-12 09:00", "2026-07-12 10:00", false);
    expect(session.pomodoroEnabled).toBe(false);
    session.initializeCreate({}, "2026-07-12 09:00", "2026-07-12 10:00", false);
    expect(session.pomodoroEnabled).toBe(true);
    session.initializeCreate({ pomodoroConfig: undefined, allDay: true }, "2026-07-12 00:00", "2026-07-12 00:00", true);
    expect(session.pomodoroEnabled).toBe(true);
  });

  it("carries the music output device through the draft and keeps it when the project changes", () => {
    const selected = project();
    const { session } = controller(selected, { mode: "edit" });
    session.initializeEdit(event("plain"));
    expect(session.saveData().musicOutputDevice).toBe("desktop");
    session.initializeEdit(event("phone", { musicOutputDevice: "mobile" }));
    session.handlePlaceSelect({ kind: "project", id: selected.id });
    expect(session.saveData().musicOutputDevice).toBe("mobile");
    session.initializeCreate({ musicOutputDevice: "mobile" }, "2026-07-12 09:00", "2026-07-12 10:00", false);
    expect(session.changesPayload().musicOutputDevice).toBe("mobile");
  });

  it("takes the color of the selected project", () => {
    const existing = project({ color: 2 });
    const { session } = controller(existing);
    session.initializeCreate({ color: 5 }, "2026-07-12 09:00", "2026-07-12 10:00", false);

    session.handlePlaceSelect({ kind: "project", id: existing.id });

    expect(session.color).toBe(2);
  });

  it("takes the color the person chose for a place over the color of its avatar", () => {
    const existing = project({ color: 2 });
    const { session } = controller(existing, { groups: [group({ color: 4 })] });
    session.initializeCreate({}, "2026-07-12 09:00", "2026-07-12 10:00", false);
    savePersonalEventColor({ kind: "project", id: existing.id }, 9);
    savePersonalEventColor(NO_EVENT_PLACE, 7);
    try {
      session.handlePlaceSelect({ kind: "project", id: existing.id });
      expect(session.color).toBe(9);
      session.handlePlaceSelect({ kind: "group", id: "group-1" });
      expect(session.color).toBe(4);
      session.handlePlaceSelect(NO_EVENT_PLACE);
      expect(session.color).toBe(7);
    } finally {
      savePersonalEventColor({ kind: "project", id: existing.id }, undefined);
      savePersonalEventColor(NO_EVENT_PLACE, undefined);
    }
  });

  it("keeps the color of an existing event that leaves its project", () => {
    const existing = project({ color: 2 });
    const { session } = controller(existing, { mode: "edit" });
    session.initializeEdit(event("colored", { projectId: existing.id, color: 3 }));
    savePersonalEventColor(NO_EVENT_PLACE, 7);
    try {
      session.handlePlaceSelect(NO_EVENT_PLACE);
      expect(session.color).toBe(3);
    } finally {
      savePersonalEventColor(NO_EVENT_PLACE, undefined);
    }
  });

  it("moves a new event to a group with the color and defaults of the group", () => {
    const { session, onChange } = controller(undefined, {
      groups: [group({ color: 4 })],
      eventDefaults: [{
        ...EMPTY_EVENT_DEFAULTS,
        createdAt: "2026-07-12T00:00:00Z",
        updatedAt: "2026-07-12T00:00:00Z",
        id: "group-1",
        defaultEventName: "Office hours",
        defaultEventDurationMinutes: 45,
        defaultPomodoroMode: "none",
      }],
    });
    session.initializeCreate({ projectId: "project-1" }, "2026-07-12 09:00", "2026-07-12 09:30", false);

    session.handlePlaceSelect({ kind: "group", id: "group-1" });

    expect(session.color).toBe(4);
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({
      title: "Office hours",
      projectId: undefined,
      projectGroupId: "group-1",
      end: "2026-07-12 09:45",
    }));
  });

  it("keeps the title and time when a group has no saved defaults", () => {
    const { session } = controller(undefined, { groups: [group()] });
    session.initializeCreate({ title: "Mine" }, "2026-07-12 09:00", "2026-07-12 09:30", false);

    session.handlePlaceSelect({ kind: "group", id: "group-1" });

    expect(session.title).toBe("Mine");
    expect(session.endTime).toBe("09:30");
  });

  it("names a new event after its project or group where no default name is saved", () => {
    const unnamed = project({ id: "project-1", name: "Thesis", defaultEventName: null });
    const { session } = controller(unnamed, { groups: [group()] });
    session.initializeCreate({}, "2026-07-12 09:00", "2026-07-12 09:30", false);

    session.handlePlaceSelect({ kind: "project", id: "project-1" });
    expect(session.title).toBe("Thesis");
    session.handlePlaceSelect({ kind: "group", id: "group-1" });
    expect(session.title).toBe("Work");
    session.handlePlaceSelect({ kind: "none" });
    expect(session.title).toBe("");

    session.title = "Mine";
    session.handlePlaceSelect({ kind: "project", id: "project-1" });
    expect(session.title).toBe("Mine");
  });

  it("keeps the name of an existing event that moves to another place", () => {
    const unnamed = project({ id: "project-1", name: "Thesis", defaultEventName: null });
    const { session } = controller(unnamed, { groups: [group()], mode: "edit" });
    session.initializeEdit(event("named", { title: "Work", projectGroupId: "group-1" }));

    session.handlePlaceSelect({ kind: "project", id: "project-1" });

    expect(session.title).toBe("Work");
  });

  it("replaces a name filled in by the previous place and keeps a typed one", () => {
    const eventDefaults: EventDefaults[] = [NO_PROJECT_EVENT_DEFAULTS_ID, "group-1"].map((id) => ({
      ...EMPTY_EVENT_DEFAULTS,
      createdAt: "2026-07-12T00:00:00Z",
      updatedAt: "2026-07-12T00:00:00Z",
      id,
      defaultEventName: id === "group-1" ? "Practice" : "Errand",
    }));
    const { session } = controller(undefined, { eventDefaults, groups: [group()] });
    session.initializeCreate({ title: "Errand" }, "2026-07-12 09:00", "2026-07-12 09:30", false);
    session.handlePlaceSelect({ kind: "group", id: "group-1" });
    expect(session.title).toBe("Practice");

    session.title = "Call the bank";
    session.handlePlaceSelect({ kind: "none" });
    expect(session.title).toBe("Call the bank");
  });

  it("applies the defaults of events without a project only to a new event", () => {
    const eventDefaults: EventDefaults[] = [{
      ...EMPTY_EVENT_DEFAULTS,
      createdAt: "2026-07-12T00:00:00Z",
      updatedAt: "2026-07-12T00:00:00Z",
      id: NO_PROJECT_EVENT_DEFAULTS_ID,
      defaultEventDurationMinutes: 45,
    }];
    const created = controller(undefined, { eventDefaults }).session;
    created.initializeCreate({ projectGroupId: "group-1" }, "2026-07-12 09:00", "2026-07-12 09:30", false);
    created.handlePlaceSelect({ kind: "none" });
    expect(created.endTime).toBe("09:45");

    const edited = controller(undefined, { eventDefaults, mode: "edit" }).session;
    edited.initializeEdit(event("opened", {
      projectGroupId: "group-1", start: "2026-07-12 09:00", end: "2026-07-12 09:30",
    }));
    edited.handlePlaceSelect({ kind: "none" });
    expect(edited.place).toEqual({ kind: "none" });
    expect(edited.endTime).toBe("09:30");
  });
});
