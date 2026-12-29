import type { EventPlace } from "$lib/calendar/event-place";
import {
  NO_PROJECT_EVENT_DEFAULTS_ID,
  PROJECT_CREATE_DEFAULTS,
  type EventDefaults,
  type EventDefaultValues,
  type Project,
} from "$lib/projects/types";

/** What the event defaults editor edits: a project, a project group, or events without a project. */
export type EventDefaultsTarget = EventPlace;

/** Music assignments a new event copies, by the owner they are stored under. */
export interface EventDefaultMusicOwner {
  kind: "project-default" | "event-default";
  id: string;
}

export interface EventDefaultsSource {
  projects: readonly Project[];
  eventDefaults: readonly EventDefaults[];
}

/** Values the editor starts from where nothing is saved, which match a new event without defaults. */
export const EMPTY_EVENT_DEFAULTS: EventDefaultValues = {
  defaultEventName: null,
  defaultEventTimeMode: PROJECT_CREATE_DEFAULTS.defaultEventTimeMode,
  defaultEventDurationMinutes: null,
  defaultPomodoroMode: PROJECT_CREATE_DEFAULTS.defaultPomodoroMode,
  defaultPomodoroPresetKey: PROJECT_CREATE_DEFAULTS.defaultPomodoroPresetKey,
  defaultIdleSettingsSource: PROJECT_CREATE_DEFAULTS.defaultIdleSettingsSource,
  defaultIdlePauseEnabled: PROJECT_CREATE_DEFAULTS.defaultIdlePauseEnabled,
  defaultIdleThresholdMinutes: PROJECT_CREATE_DEFAULTS.defaultIdleThresholdMinutes,
};

/** The `event_defaults` row id of a place, or null for a project, which keeps its defaults in its own row. */
export function eventDefaultsRowId(place: EventPlace): string | null {
  switch (place.kind) {
    case "project":
      return null;
    case "group":
      return place.id;
    case "none":
      return NO_PROJECT_EVENT_DEFAULTS_ID;
  }
}

/**
 * The defaults a new event in `place` copies, or undefined where none are saved. A project never falls back to the
 * defaults of its group.
 */
export function eventDefaultsForPlace(source: EventDefaultsSource, place: EventPlace): EventDefaultValues | undefined {
  if (place.kind === "project") return source.projects.find((project) => project.id === place.id);
  const id = eventDefaultsRowId(place);
  return source.eventDefaults.find((defaults) => defaults.id === id);
}

/** The owner of the default music of a place. */
export function eventDefaultMusicOwner(place: EventPlace): EventDefaultMusicOwner {
  return place.kind === "project"
    ? { kind: "project-default", id: place.id }
    : { kind: "event-default", id: place.kind === "group" ? place.id : NO_PROJECT_EVENT_DEFAULTS_ID };
}

/** What gives a place its name. */
export interface EventPlaceOwners {
  projectById(id: string | undefined): { name: string } | undefined;
  groupById(id: string | undefined): { name: string } | undefined;
}

/** The name of the project or group of a place, which events without a project do not have. */
export function eventPlaceName(owners: EventPlaceOwners, place: EventPlace): string | undefined {
  if (place.kind === "project") return owners.projectById(place.id)?.name;
  if (place.kind === "group") return owners.groupById(place.id)?.name;
  return undefined;
}

/**
 * The name a new event in `place` starts with: the default name saved for the place, or else the name of its project
 * or group. Events without a project start unnamed unless a default name is saved for them.
 */
export function defaultEventNameForPlace(source: EventDefaultsSource & EventPlaceOwners, place: EventPlace): string | null {
  return eventDefaultsForPlace(source, place)?.defaultEventName ?? eventPlaceName(source, place) ?? null;
}
