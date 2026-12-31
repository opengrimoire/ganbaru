import type { EventPlace } from "$lib/calendar/event-place";
import { PALETTE_SIZE, type EventColor } from "$lib/calendar/types";
import { NO_PROJECT_EVENT_DEFAULTS_ID } from "$lib/projects/types";
import { getConfigKey, setConfigKey } from "$lib/vault/config";

/**
 * Portable preference that holds the event color a person chose for each place, one entry per place. It stays out of
 * the shared event defaults, so the people of a shared project each keep their own color.
 */
export const EVENT_COLOR_BY_PLACE_CONFIG_KEY = "calendar.eventColorByPlace";

/** The projects and groups that give their color to the events of their place. */
export interface EventColorOwners {
  projectById(id: string): { color?: EventColor } | undefined;
  groupById(id: string): { color?: EventColor } | undefined;
}

/** The entry of a place in the preference: the id of its project or group, or one fixed id for events without a project. */
export function eventColorPlaceKey(place: EventPlace): string {
  return place.kind === "none" ? NO_PROJECT_EVENT_DEFAULTS_ID : place.id;
}

/** Reads a stored event color defensively, as undefined where it is not a slot of the palette. */
export function parsePersonalEventColor(value: unknown): EventColor | undefined {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value < PALETTE_SIZE
    ? value
    : undefined;
}

/** The event color the person chose for `place`, or undefined where its events follow the avatar color. */
export function personalEventColor(place: EventPlace): EventColor | undefined {
  return parsePersonalEventColor(
    getConfigKey<unknown>(`${EVENT_COLOR_BY_PLACE_CONFIG_KEY}.${eventColorPlaceKey(place)}`, undefined),
  );
}

/** Saves the event color the person chose for `place`; undefined returns its events to the avatar color. */
export function savePersonalEventColor(place: EventPlace, color: EventColor | undefined): void {
  setConfigKey(`${EVENT_COLOR_BY_PLACE_CONFIG_KEY}.${eventColorPlaceKey(place)}`, color);
}

/** The color of the avatar of a place, which events without a project do not have. */
export function avatarEventColor(owners: EventColorOwners, place: EventPlace): EventColor | undefined {
  if (place.kind === "project") return owners.projectById(place.id)?.color;
  if (place.kind === "group") return owners.groupById(place.id)?.color;
  return undefined;
}

/** The color a new event in `place` starts with: the one the person chose, or else the avatar color. */
export function defaultEventColor(owners: EventColorOwners, place: EventPlace): EventColor | undefined {
  return personalEventColor(place) ?? avatarEventColor(owners, place);
}
