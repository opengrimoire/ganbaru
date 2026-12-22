/**
 * Shared vocabulary for the Contacts and sharing experience: the access ladder every Share dialog uses, the role
 * vocabulary the invitation mock still reads, and the participant picker's groups and selection.
 * docs/features/collaboration/README.md owns the product rules.
 */

import { COLLABORATION_CAPABILITIES, type AccessLevel, type CollaborationCapability } from "$lib/api/collaboration";
import type { Contact } from "$lib/api/contacts";
import type { ChatAiAgentRead } from "$lib/chat/contracts";
import { personMatchesQuery } from "$lib/contacts/names";

/** A project member the participant picker offers. */
export interface PickablePerson {
  personKey: string;
  /** The name to show, already localized when no source names the person. */
  name: string;
  /** Hue of the person's avatar in degrees, 0 to 359. */
  hue: number;
}

/** Where the picker's people source stands: its read running, failed with a retry, or answered. */
export type PickablePeopleRead =
  | { phase: "loading" }
  | { phase: "failed"; retry: () => void }
  | { phase: "loaded"; people: readonly PickablePerson[] };

/**
 * The pick of a single-choice picker: nothing running, the pick of one person running, or that pick failed with the
 * message to show. The picker's owner holds it and moves it between phases.
 */
export type PersonPickState =
  | { phase: "idle" }
  | { phase: "running"; personKey: string }
  | { phase: "failed"; person: PickablePerson; message: string };

/** What the participant picker confirms. Each kind keeps its own type, so none can stand in for another. */
export interface ParticipantSelection {
  agents: ChatAiAgentRead[];
  contacts: Contact[];
  people: PickablePerson[];
}

/** How one kind of participant is identified and searched in the picker. */
export interface ParticipantKind<T> {
  id: (entry: T) => string;
  /** Whether the entry matches the search; an empty search matches every entry. */
  matches: (entry: T, query: string) => boolean;
}

export const AGENT_PARTICIPANT: ParticipantKind<ChatAiAgentRead> = {
  id: (agent) => agent.participant.id,
  matches: (agent, query) => agent.participant.displayName.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()),
};

/** A contact is identified by its person key, the identity other people's records name it by, and found by the display name or the full name it shares. */
export const CONTACT_PARTICIPANT: ParticipantKind<Contact> = {
  id: (contact) => contact.publicKey,
  matches: personMatchesQuery,
};

/** A project member is identified by their person key and found by the name the picker shows. */
export const PERSON_PARTICIPANT: ParticipantKind<PickablePerson> = {
  id: (person) => person.personKey,
  matches: (person, query) => person.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()),
};

/**
 * Whether the picker offers one kind of participant only, so the trigger that opened it already says what it adds and
 * the panel needs neither a title nor group labels.
 */
export function pickerOffersOneKind(kinds: { contacts: boolean; agents: boolean; people: boolean }): boolean {
  return Number(kinds.contacts) + Number(kinds.agents) + Number(kinds.people) === 1;
}

/** One group of the picker: why it offers nobody, or who it offers, with the selected entries in list order. */
export interface ParticipantGroup<T> {
  status: "empty" | "allAdded" | "noMatches" | "listed";
  /** Entries that can be picked and match the search. */
  matching: T[];
  /** Entries chosen and still available, whether or not they match the search. */
  selected: T[];
}

/**
 * Builds one picker group. Entries that are already members are never offered, and a selected entry that stopped being
 * available (a contact blocked meanwhile, an agent added elsewhere) leaves the selection.
 */
export function participantGroup<T>(
  entries: readonly T[],
  kind: ParticipantKind<T>,
  memberIds: ReadonlySet<string>,
  selectedIds: ReadonlySet<string>,
  query: string,
): ParticipantGroup<T> {
  const candidates = entries.filter((entry) => !memberIds.has(kind.id(entry)));
  const matching = candidates.filter((entry) => kind.matches(entry, query));
  const selected = candidates.filter((entry) => selectedIds.has(kind.id(entry)));
  if (entries.length === 0) return { status: "empty", matching, selected };
  if (candidates.length === 0) return { status: "allAdded", matching, selected };
  return { status: matching.length === 0 ? "noMatches" : "listed", matching, selected };
}

/** Levels a person can be invited with or moved to; ownership is transferred, never granted. */
export const GRANTABLE_ACCESS_LEVELS = ["can_view", "can_comment", "can_edit", "full_access"] as const satisfies readonly AccessLevel[];
export type GrantableAccessLevel = (typeof GRANTABLE_ACCESS_LEVELS)[number];

/** Level an invitation offers until the inviter chooses another. */
export const DEFAULT_INVITE_LEVEL: GrantableAccessLevel = "can_edit";

/** Capabilities each level grants, mirroring the presets in `ganbaru-sync-contracts`. */
const LEVEL_CAPABILITIES: Readonly<Record<AccessLevel, readonly CollaborationCapability[]>> = {
  can_view: [],
  can_comment: ["comment"],
  can_edit: ["comment", "edit_tasks", "edit_notes"],
  full_access: COLLABORATION_CAPABILITIES,
  owner: COLLABORATION_CAPABILITIES,
};

/** The capabilities a level grants, in the canonical capability order. */
export function capabilitiesForLevel(level: AccessLevel): CollaborationCapability[] {
  return [...LEVEL_CAPABILITIES[level]];
}

/** The grantable level whose preset equals `capabilities` exactly, or null for a custom set. */
export function levelForCapabilities(capabilities: readonly CollaborationCapability[]): GrantableAccessLevel | null {
  const held = new Set(capabilities);
  return (
    GRANTABLE_ACCESS_LEVELS.find((level) => {
      const preset = LEVEL_CAPABILITIES[level];
      return preset.length === held.size && preset.every((capability) => held.has(capability));
    }) ?? null
  );
}

/** Narrows text such as a select value to a grantable level. */
export function readGrantableLevel(value: string): GrantableAccessLevel | null {
  return GRANTABLE_ACCESS_LEVELS.find((level) => level === value) ?? null;
}

export const MEMBER_ROLES = ["owner", "administrator", "member", "guest", "custom"] as const;
export type MemberRole = (typeof MEMBER_ROLES)[number];

/** Roles a person can be invited with; ownership is transferred, never granted through an invitation. */
export const INVITABLE_MEMBER_ROLES = ["administrator", "member", "guest", "custom"] as const;

export const NOTES_SHARE_ROLES = ["view", "comment", "edit", "full"] as const;
export type NotesShareRole = (typeof NOTES_SHARE_ROLES)[number];

export const NOTES_SHARE_SCOPES = ["page", "subtree"] as const;
export type NotesShareScope = (typeof NOTES_SHARE_SCOPES)[number];

export const NOTES_LINK_ACCESS = ["off", "view", "comment"] as const;
export type NotesLinkAccess = (typeof NOTES_LINK_ACCESS)[number];
