import type { EventPlace } from "$lib/calendar/event-place";
import { eventDefaultMusicOwner, type EventDefaultMusicOwner } from "$lib/projects/event-defaults";
import { getConfigKey, setConfigKey } from "$lib/vault/config";

/**
 * Portable preference that says, per project, whether its new events take the default music of its group. It is
 * personal like the music itself, so the people of a shared project each choose.
 */
export const GROUP_MUSIC_BY_PROJECT_CONFIG_KEY = "calendar.groupMusicByProject";

/** What decides whose default music the new events of a project copy. */
export interface GroupMusicInput {
  /** The group the person keeps the project in, or null outside every group. */
  groupId: string | null;
  /** What the person chose for the project, or undefined while they chose nothing. */
  choice: boolean | undefined;
  /** Whether the project has default music of its own saved. */
  hasOwnMusic: boolean;
}

/** Reads a stored choice defensively, as undefined where it is not a boolean. */
export function parseGroupMusicChoice(value: unknown): boolean | undefined {
  return typeof value === "boolean" ? value : undefined;
}

/** What the person chose for `projectId`, or undefined while they chose nothing. */
export function groupMusicChoice(projectId: string): boolean | undefined {
  return parseGroupMusicChoice(getConfigKey<unknown>(`${GROUP_MUSIC_BY_PROJECT_CONFIG_KEY}.${projectId}`, undefined));
}

/** Saves whether the new events of `projectId` take the default music of its group. */
export function saveGroupMusicChoice(projectId: string, followsGroup: boolean): void {
  setConfigKey(`${GROUP_MUSIC_BY_PROJECT_CONFIG_KEY}.${projectId}`, followsGroup);
}

/**
 * Whether the new events of a project take the default music of its group. Without a choice, a project follows its
 * group until it has music of its own, so a new project needs no setup and a project with music keeps it.
 */
export function followsGroupMusic({ groupId, choice, hasOwnMusic }: GroupMusicInput): boolean {
  return groupId !== null && (choice ?? !hasOwnMusic);
}

/** The owner of the music a new event in `place` copies: the group of a project that follows it, or else the place. */
export function newEventMusicOwner(place: EventPlace, input: GroupMusicInput): EventDefaultMusicOwner {
  return place.kind === "project" && input.groupId !== null && followsGroupMusic(input)
    ? eventDefaultMusicOwner({ kind: "group", id: input.groupId })
    : eventDefaultMusicOwner(place);
}
