import type { CalendarEvent } from "$lib/calendar/types";

/** Where a Calendar event belongs: a project, a project group, or neither. */
export type EventPlace =
  | { kind: "project"; id: string }
  | { kind: "group"; id: string }
  | { kind: "none" };

export const NO_EVENT_PLACE: EventPlace = { kind: "none" };

type EventPlaceIds = Pick<CalendarEvent, "projectId" | "projectGroupId">;

/** The place an event's stored ids name. */
export function eventPlace(event: EventPlaceIds): EventPlace {
  if (event.projectId) return { kind: "project", id: event.projectId };
  if (event.projectGroupId) return { kind: "group", id: event.projectGroupId };
  return NO_EVENT_PLACE;
}

/** The stored ids of a place, with the id it does not use set to undefined so a patch clears it. */
export function eventPlaceIds(place: EventPlace): { projectId: string | undefined; projectGroupId: string | undefined } {
  return {
    projectId: place.kind === "project" ? place.id : undefined,
    projectGroupId: place.kind === "group" ? place.id : undefined,
  };
}

/** The id of the project or group a place names. */
export function eventPlaceId(place: EventPlace): string | undefined {
  return place.kind === "none" ? undefined : place.id;
}

/** Whether two places name the same project, the same group, or both neither. */
export function sameEventPlace(left: EventPlace, right: EventPlace): boolean {
  return left.kind === right.kind && eventPlaceId(left) === eventPlaceId(right);
}
