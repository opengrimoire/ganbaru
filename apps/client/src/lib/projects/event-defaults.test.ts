import { describe, expect, it } from "vitest";
import { NO_EVENT_PLACE } from "$lib/calendar/event-place";
import {
  EMPTY_EVENT_DEFAULTS,
  defaultEventNameForPlace,
  eventPlaceName,
  type EventDefaultsSource,
  type EventPlaceOwners,
} from "./event-defaults";
import { NO_PROJECT_EVENT_DEFAULTS_ID, type EventDefaults, type Project } from "$lib/projects/types";

function project(id: string, name: string, defaultEventName: string | null): Project {
  return {
    ...EMPTY_EVENT_DEFAULTS,
    id,
    name,
    groupId: null,
    orderKey: "a0",
    status: "active",
    defaultEventName,
    createdAt: "2026-07-12T00:00:00Z",
    updatedAt: "2026-07-12T00:00:00Z",
  };
}

function saved(id: string, defaultEventName: string | null): EventDefaults {
  return {
    ...EMPTY_EVENT_DEFAULTS,
    id,
    defaultEventName,
    createdAt: "2026-07-12T00:00:00Z",
    updatedAt: "2026-07-12T00:00:00Z",
  };
}

function source(eventDefaults: EventDefaults[] = []): EventDefaultsSource & EventPlaceOwners {
  const projects = [project("thesis", "Thesis", null), project("novel", "Novel", "Writing session")];
  const groups = [{ id: "work", name: "Work" }, { id: "home", name: "Home" }];
  return {
    projects,
    eventDefaults,
    projectById: (id) => projects.find((candidate) => candidate.id === id),
    groupById: (id) => groups.find((candidate) => candidate.id === id),
  };
}

describe("eventPlaceName", () => {
  it("names a project or a group and nothing else", () => {
    expect(eventPlaceName(source(), { kind: "project", id: "thesis" })).toBe("Thesis");
    expect(eventPlaceName(source(), { kind: "group", id: "home" })).toBe("Home");
    expect(eventPlaceName(source(), { kind: "project", id: "gone" })).toBeUndefined();
    expect(eventPlaceName(source(), NO_EVENT_PLACE)).toBeUndefined();
  });
});

describe("defaultEventNameForPlace", () => {
  it("uses the name of a project until a default name is saved for it", () => {
    expect(defaultEventNameForPlace(source(), { kind: "project", id: "thesis" })).toBe("Thesis");
    expect(defaultEventNameForPlace(source(), { kind: "project", id: "novel" })).toBe("Writing session");
  });

  it("uses the name of a group with no saved defaults or with defaults that leave the name empty", () => {
    const defaults = [saved("work", null), saved("home", "Chores")];
    expect(defaultEventNameForPlace(source(), { kind: "group", id: "work" })).toBe("Work");
    expect(defaultEventNameForPlace(source(defaults), { kind: "group", id: "work" })).toBe("Work");
    expect(defaultEventNameForPlace(source(defaults), { kind: "group", id: "home" })).toBe("Chores");
  });

  it("leaves an event without a project unnamed unless a default name is saved for it", () => {
    expect(defaultEventNameForPlace(source(), NO_EVENT_PLACE)).toBeNull();
    expect(defaultEventNameForPlace(source([saved(NO_PROJECT_EVENT_DEFAULTS_ID, "Errand")]), NO_EVENT_PLACE)).toBe("Errand");
  });

  it("gives no name for a project or group that is gone", () => {
    expect(defaultEventNameForPlace(source(), { kind: "project", id: "gone" })).toBeNull();
    expect(defaultEventNameForPlace(source(), { kind: "group", id: "gone" })).toBeNull();
  });
});
