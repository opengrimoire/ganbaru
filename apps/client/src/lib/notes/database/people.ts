import { isAgentParticipantId } from "$lib/chat/agents/agent-participant-id";
import { isPersonId } from "$lib/contacts/person-id";
import type { PeopleEdit, PersonHolder } from "$lib/projects/assignees";

/**
 * People property values of Notes databases, as the native Notes writes and sync admission check them. A value is a
 * list of entries: a person by contact id, a Chat agent by participant id, someone outside the vault by a typed name,
 * or an imported entry that keeps its imported id and name. References never carry a copied name, so the name shown
 * always comes from the current card of the person or agent.
 */

/** Most entries one People value holds, matching the native limit. */
export const NOTES_PEOPLE_MAX_ENTRIES = 100;
/** Most characters of an outside name, matching the native limit. */
export const NOTES_PERSON_NAME_MAX_CHARS = 200;
/** Prefix of the group key of an outside or imported name, matching the native group keys. */
const NAME_GROUP_PREFIX = "name:";

/** One entry of a People value. */
export type NotesPersonEntry =
  | { kind: "member"; id: string }
  | { kind: "agent"; id: string }
  | { kind: "outside"; name: string }
  | { kind: "imported"; id: string; name: string | null };

/** One entry of a People value as the native side stores it. */
export type NotesPersonWireEntry = { id: string } | { name: string } | { id: string; name: string | null };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Whether `text` is non-empty, within the name limit, and free of control characters. */
function isBoundedText(text: string): boolean {
  return text.trim() !== "" && [...text].length <= NOTES_PERSON_NAME_MAX_CHARS && !/\p{Cc}/u.test(text);
}

/**
 * Reads one stored entry, or null when it breaks an entry rule.
 *
 * @param value One item of a stored People value.
 */
export function readNotesPersonEntry(value: unknown): NotesPersonEntry | null {
  if (!isRecord(value)) return null;
  const { id, name } = value;
  if (id !== undefined) {
    if (typeof id !== "string") return null;
    if (isPersonId(id)) return Object.keys(value).length === 1 ? { kind: "member", id } : null;
    if (isAgentParticipantId(id)) return Object.keys(value).length === 1 ? { kind: "agent", id } : null;
    if (!isBoundedText(id)) return null;
    if (name === undefined || name === null) return { kind: "imported", id, name: null };
    return typeof name === "string" && [...name].length <= NOTES_PERSON_NAME_MAX_CHARS ? { kind: "imported", id, name: name || null } : null;
  }
  if (typeof name !== "string" || Object.keys(value).length !== 1) return null;
  return name.trim() === name && isBoundedText(name) ? { kind: "outside", name } : null;
}

/**
 * The entries of a stored People value that keep the entry rules, so a broken entry never hides the rest.
 *
 * @param payload The stored People payload.
 */
export function readNotesPeopleEntries(payload: unknown): NotesPersonEntry[] {
  if (!Array.isArray(payload)) return [];
  return payload.flatMap((item) => {
    const entry = readNotesPersonEntry(item);
    return entry ? [entry] : [];
  });
}

/** The key two entries repeat each other under: the id, or the name of an outside entry. */
function repeatKey(entry: NotesPersonEntry): string {
  return entry.kind === "outside" ? `${NAME_GROUP_PREFIX}${entry.name}` : `id:${entry.id}`;
}

/**
 * Whether `entries` form a People value the native side accepts: at most the entry limit, with no id or outside name
 * twice.
 */
export function isValidNotesPeopleValue(entries: readonly NotesPersonEntry[]): boolean {
  if (entries.length > NOTES_PEOPLE_MAX_ENTRIES) return false;
  const keys = entries.map(repeatKey);
  return new Set(keys).size === keys.length;
}

/** The stored shape of `entries`. */
export function notesPeopleWire(entries: readonly NotesPersonEntry[]): NotesPersonWireEntry[] {
  return entries.map((entry): NotesPersonWireEntry => {
    if (entry.kind === "outside") return { name: entry.name };
    if (entry.kind === "imported") return entry.name === null ? { id: entry.id } : { id: entry.id, name: entry.name };
    return { id: entry.id };
  });
}

/** The people and agents `entries` name, in order, as the holders a people picker checks. */
export function notesPeopleHolders(entries: readonly NotesPersonEntry[]): PersonHolder[] {
  return entries.flatMap((entry): PersonHolder[] => {
    if (entry.kind === "member") return [{ kind: "person", participantId: entry.id }];
    if (entry.kind === "agent") return [{ kind: "agent", participantId: entry.id }];
    return [];
  });
}

/** The name an outside or imported entry shows; imported entries without a name show their imported id. */
function typedName(entry: NotesPersonEntry & { kind: "outside" | "imported" }): string {
  return entry.kind === "outside" ? entry.name : (entry.name ?? entry.id);
}

/** The outside and imported names `entries` hold, in order and without repeats, as a picker lists them. */
export function notesPeopleTypedNames(entries: readonly NotesPersonEntry[]): string[] {
  const names = entries.flatMap((entry) => (entry.kind === "outside" || entry.kind === "imported" ? [typedName(entry)] : []));
  return [...new Set(names)];
}

/** Whether `entry` is the one `edit` changes; removing a typed name removes the imported entries showing it too. */
function entryMatchesEdit(entry: NotesPersonEntry, edit: PeopleEdit): boolean {
  if (edit.kind === "member") return entry.kind === "member" && entry.id === edit.personId;
  if (edit.kind === "agent") return entry.kind === "agent" && entry.id === edit.agentId;
  const name = edit.name.trim();
  if (entry.kind === "outside") return entry.name === name;
  return edit.action === "unassign" && entry.kind === "imported" && typedName(entry) === name;
}

/** The entry `edit` adds, or null for a blank or overlong outside name. */
function entryOfEdit(edit: PeopleEdit): NotesPersonEntry | null {
  if (edit.kind === "member") return { kind: "member", id: edit.personId };
  if (edit.kind === "agent") return { kind: "agent", id: edit.agentId };
  const name = edit.name.trim();
  return isBoundedText(name) ? { kind: "outside", name } : null;
}

/**
 * The entries of a People value after `edit`: an added entry goes last, and adding one already listed or a blank name
 * changes nothing. Adding past the entry limit changes nothing either, since the native side refuses it.
 */
export function applyNotesPeopleEdit(entries: readonly NotesPersonEntry[], edit: PeopleEdit): NotesPersonEntry[] {
  if (edit.action === "unassign") return entries.filter((entry) => !entryMatchesEdit(entry, edit));
  if (entries.some((entry) => entryMatchesEdit(entry, edit)) || entries.length >= NOTES_PEOPLE_MAX_ENTRIES) return [...entries];
  const added = entryOfEdit(edit);
  return added ? [...entries, added] : [...entries];
}

/** Whether two People values list the same entries in the same order. */
export function sameNotesPeopleEntries(left: readonly NotesPersonEntry[], right: readonly NotesPersonEntry[]): boolean {
  return left.length === right.length && left.every((entry, index) => {
    const other = right[index];
    if (other === undefined || other.kind !== entry.kind) return false;
    if (entry.kind === "outside") return other.kind === "outside" && other.name === entry.name;
    if (entry.kind === "imported") return other.kind === "imported" && other.id === entry.id && other.name === entry.name;
    return "id" in other && other.id === entry.id;
  });
}

/**
 * The key a People entry groups rows under, matching the native group keys: the id of a reference or imported entry,
 * and the prefixed name of an outside entry.
 */
export function notesPersonGroupKey(entry: NotesPersonEntry): string {
  return entry.kind === "outside" ? `${NAME_GROUP_PREFIX}${entry.name}` : entry.id;
}

/** Names the people and agents of a People value by id; returns null for an id this device cannot name. */
export type NotesPeopleNameLookup = (id: string) => string | null;

/** Localized texts for entries a lookup cannot name. */
export interface NotesPeopleFallbackNames {
  /** A person this device does not know. */
  person: string;
  /** An agent this device does not know. */
  agent: string;
}

/**
 * The name one entry shows: the current name of a person or agent, the typed or imported name, or a localized
 * fallback when the person or agent is not known here.
 */
export function notesPersonEntryName(entry: NotesPersonEntry, lookup: NotesPeopleNameLookup, fallback: NotesPeopleFallbackNames): string {
  if (entry.kind === "outside" || entry.kind === "imported") return typedName(entry);
  return lookup(entry.id) ?? (entry.kind === "agent" ? fallback.agent : fallback.person);
}

/**
 * The name a People group shows for group key `key`, as built by {@link notesPersonGroupKey}.
 *
 * @param entries Entries of the rows on screen, which name an imported group by its imported name.
 */
export function notesPeopleGroupName(
  key: string,
  entries: readonly NotesPersonEntry[],
  lookup: NotesPeopleNameLookup,
  fallback: NotesPeopleFallbackNames,
): string {
  const entry = entries.find((candidate) => notesPersonGroupKey(candidate) === key);
  if (entry) return notesPersonEntryName(entry, lookup, fallback);
  if (key.startsWith(NAME_GROUP_PREFIX)) return key.slice(NAME_GROUP_PREFIX.length);
  if (isPersonId(key)) return lookup(key) ?? fallback.person;
  if (isAgentParticipantId(key)) return lookup(key) ?? fallback.agent;
  return key;
}

/** A person or agent a database's People values name, with the label this device knows. */
export interface NotesPeopleLabel {
  /** The contact id of a person or the participant id of an agent. */
  id: string;
  /** Null when this device does not know the person or agent. */
  name: string | null;
  /** Hue in degrees, 0 to 359, or null when there is none to show. */
  hue: number | null;
  /** Whether the entry is the viewer. */
  own: boolean;
}
