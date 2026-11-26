/**
 * Bookkeeping for the inbox reads and what the person has seen, kept pure so the store only stores the values.
 *
 * Every read takes the next number of one sequence. A read is applied only when it is newer than the last applied one,
 * so an older read that finishes late never brings back an invitation that was already announced. Resetting, when the
 * vault changes, makes every read already running stale, so nothing from the previous vault lands.
 */

export interface ReadSequence {
  /** The number the last started read took. */
  issued: number;
  /** The number of the newest read that was applied. */
  applied: number;
}

export const EMPTY_READ_SEQUENCE: ReadSequence = { issued: 0, applied: 0 };

/** Starts a read and returns its number. */
export function startRead(sequence: ReadSequence): { sequence: ReadSequence; number: number } {
  const number = sequence.issued + 1;
  return { sequence: { ...sequence, issued: number }, number };
}

/** Applies a finished read when it is newer than every applied one; `applied` is false for a stale read. */
export function applyRead(sequence: ReadSequence, number: number): { sequence: ReadSequence; applied: boolean } {
  if (number <= sequence.applied) return { sequence, applied: false };
  return { sequence: { ...sequence, applied: number }, applied: true };
}

/** Makes every read started so far stale. */
export function resetReads(sequence: ReadSequence): ReadSequence {
  return { issued: sequence.issued, applied: sequence.issued };
}

/** What the person has seen in the open inbox, and what was new when it was last opened. */
export interface SeenState {
  seen: ReadonlySet<string>;
  unread: ReadonlySet<string>;
}

export const EMPTY_SEEN_STATE: SeenState = { seen: new Set(), unread: new Set() };

/** Records `keys` as seen; the ones seen for the first time keep an unread mark until the inbox opens again. */
export function markSeen(state: SeenState, keys: readonly string[]): SeenState {
  const fresh = keys.filter((key) => !state.seen.has(key));
  if (fresh.length === 0) return state;
  return { seen: new Set([...state.seen, ...fresh]), unread: new Set([...state.unread, ...fresh]) };
}

/** Opening the inbox clears the unread marks of the previous visit before marking what waits now. */
export function openInbox(state: SeenState, keys: readonly string[] | null): SeenState {
  const cleared: SeenState = { seen: state.seen, unread: new Set() };
  return keys === null ? cleared : markSeen(cleared, keys);
}

/** How many of `keys` the person has not seen; the launcher badge shows this. */
export function unseenCount(state: SeenState, keys: readonly string[]): number {
  return keys.filter((key) => !state.seen.has(key)).length;
}

/** Version of the stored seen keys; a stored value of another version reads as nothing seen. */
const SEEN_STORE_VERSION = 1;
/** Most seen keys kept, well above what the inbox can list at once. */
export const MAX_STORED_SEEN = 512;
/** The longest key kept: a kind prefix and an id of at most 64 hex digits. */
const MAX_SEEN_KEY_LENGTH = 96;

/** The stored form of what was seen, keeping only `current` keys so the stored value stays bounded by the inbox. */
export function serializeSeen(state: SeenState, current: readonly string[]): string {
  const keys = current.filter((key) => state.seen.has(key)).slice(0, MAX_STORED_SEEN);
  return JSON.stringify({ version: SEEN_STORE_VERSION, keys });
}

/** Reads stored seen keys; anything malformed, oversized, or of another version reads as nothing seen. */
export function parseSeen(raw: string | null): SeenState {
  if (raw === null) return EMPTY_SEEN_STATE;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return EMPTY_SEEN_STATE;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return EMPTY_SEEN_STATE;
  const record = value as Record<string, unknown>;
  const keys = record.keys;
  if (record.version !== SEEN_STORE_VERSION || !Array.isArray(keys) || keys.length > MAX_STORED_SEEN) return EMPTY_SEEN_STATE;
  const seen = new Set<string>();
  for (const key of keys) {
    if (typeof key !== "string" || key.length === 0 || key.length > MAX_SEEN_KEY_LENGTH) return EMPTY_SEEN_STATE;
    seen.add(key);
  }
  return { seen, unread: new Set() };
}
