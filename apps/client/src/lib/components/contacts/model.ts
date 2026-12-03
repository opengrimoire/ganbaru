/**
 * Shared vocabulary for the Contacts and sharing experience: the access ladder every Share dialog uses, the role
 * vocabulary the invitation mock still reads, the participant picker's groups and selection, and the placeholder shown
 * behind the blurred contact card. docs/features/collaboration/README.md owns the product rules.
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

/**
 * About two thirds of a real code carrying a short display name and a LAN address (roughly 250 characters), so the
 * placeholder reads as the same kind of text without passing for the real code showing through the blur.
 */
export const CONTACT_CARD_PLACEHOLDER_LENGTH = 168;
/** The base64url alphabet real codes use, so the placeholder has the same texture. */
const PLACEHOLDER_CODE_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/** Seed behind the blurred card, so the hidden QR and code never derive from the real identity. */
const CONTACT_CARD_PLACEHOLDER_SEED = "ganbaru:contact-card-placeholder";
/**
 * Width of a version 6 QR code. A typical real code reaches version 10 (57 modules), so the placeholder is visibly
 * coarser and never looks like the real QR code under the blur.
 */
export const CONTACT_CARD_MATRIX_SIZE = 41;
const FINDER_SIZE = 7;

/** FNV-1a over UTF-16 code units, folded into a 32-bit unsigned integer. */
function fnv1a(text: string, seed = 0x811c9dc5): number {
  let hash = seed >>> 0;
  for (let index = 0; index < text.length; index += 1) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash;
}

/** Deterministic byte stream derived from a seed, so previews are stable across renders and devices. */
function hashBytes(seed: string, count: number): Uint8Array {
  const bytes = new Uint8Array(count);
  let round = 0;
  let offset = 0;
  while (offset < count) {
    const word = fnv1a(`${seed}\u0000${round}`, fnv1a(String(round)));
    for (let shift = 0; shift < 4 && offset < count; shift += 1) {
      bytes[offset] = (word >>> (shift * 8)) & 0xff;
      offset += 1;
    }
    round += 1;
  }
  return bytes;
}

/**
 * Code shown blurred in place of the real one: the same alphabet as a real code, shorter, and without the real
 * prefix, so it looks like a code without matching the actual one.
 */
export function contactCardPlaceholderCode(): string {
  const bytes = hashBytes(`code:${CONTACT_CARD_PLACEHOLDER_SEED}`, CONTACT_CARD_PLACEHOLDER_LENGTH);
  let text = "";
  for (const byte of bytes) text += PLACEHOLDER_CODE_ALPHABET[byte % PLACEHOLDER_CODE_ALPHABET.length];
  return text;
}

/** Whether a module belongs to one of the three finder patterns or their separators. */
function finderModule(row: number, column: number, size: number): boolean | null {
  const corners: Array<[number, number]> = [[0, 0], [0, size - FINDER_SIZE], [size - FINDER_SIZE, 0]];
  for (const [top, left] of corners) {
    const localRow = row - top;
    const localColumn = column - left;
    if (localRow < -1 || localColumn < -1 || localRow > FINDER_SIZE || localColumn > FINDER_SIZE) continue;
    if (localRow === -1 || localColumn === -1 || localRow === FINDER_SIZE || localColumn === FINDER_SIZE) return false;
    const ring = Math.min(localRow, localColumn, FINDER_SIZE - 1 - localRow, FINDER_SIZE - 1 - localColumn);
    return ring === 0 || ring >= 2;
  }
  return null;
}

/** QR-styled module grid shown blurred until the real card is revealed. The finder patterns are real; the data area is noise. */
export function placeholderCardMatrix(size = CONTACT_CARD_MATRIX_SIZE): { modules: boolean[]; width: number } {
  const bytes = hashBytes(`matrix:${CONTACT_CARD_PLACEHOLDER_SEED}`, Math.ceil((size * size) / 8));
  const modules: boolean[] = [];
  for (let row = 0; row < size; row += 1) {
    for (let column = 0; column < size; column += 1) {
      const finder = finderModule(row, column, size);
      if (finder !== null) {
        modules.push(finder);
        continue;
      }
      const index = row * size + column;
      const byte = bytes[index >> 3] ?? 0;
      modules.push(((byte >> (index & 7)) & 1) === 1);
    }
  }
  return { modules, width: size };
}
