import { MAX_NOTIFICATION_KEY_LENGTH, type NotificationSource } from "./model";

/**
 * Which notifications the person read on this device, kept pure so the store only stores the value. A read key stays
 * while its notification can come back, and is dropped once its source no longer lists it.
 */

/** Version of the stored keys; a stored value of another version reads as nothing read. */
const READ_STORE_VERSION = 1;
/** Most read keys kept; the oldest are dropped first. */
export const MAX_READ_KEYS = 512;

const NOTHING_READ: ReadonlySet<string> = new Set();

/** The localStorage key of one vault's read notifications. */
export function readStorageKey(vaultId: string): string {
  return `ganbaru:notifications-read:${vaultId}`;
}

/** Adds `keys` to the read ones, returning the same set when all were read already. */
export function markRead(read: ReadonlySet<string>, keys: readonly string[]): ReadonlySet<string> {
  if (keys.every((key) => read.has(key))) return read;
  const next = [...new Set([...read, ...keys])];
  return new Set(next.slice(Math.max(0, next.length - MAX_READ_KEYS)));
}

/**
 * Forgets read keys whose notification is gone, returning the same set when nothing changes. A source that did not
 * finish loading keeps its keys, since an empty list then says nothing.
 *
 * @param read The read keys.
 * @param current Keys of every listed notification, and of those a source cannot judge now.
 * @param readySources Sources whose list is complete now.
 */
export function pruneRead(
  read: ReadonlySet<string>,
  current: ReadonlySet<string>,
  readySources: ReadonlySet<NotificationSource>,
): ReadonlySet<string> {
  const ready: ReadonlySet<string> = readySources;
  const kept = [...read].filter((key) => current.has(key) || !ready.has(key.slice(0, key.indexOf(":"))));
  return kept.length === read.size ? read : new Set(kept);
}

/** The stored form of the read keys. */
export function serializeRead(read: ReadonlySet<string>): string {
  return JSON.stringify({ version: READ_STORE_VERSION, keys: [...read] });
}

/** Reads stored keys; anything malformed, oversized, or of another version reads as nothing read. */
export function parseRead(raw: string | null): ReadonlySet<string> {
  if (raw === null) return NOTHING_READ;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return NOTHING_READ;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return NOTHING_READ;
  const { version, keys } = value as Record<string, unknown>;
  if (version !== READ_STORE_VERSION || !Array.isArray(keys) || keys.length > MAX_READ_KEYS) return NOTHING_READ;
  const read = new Set<string>();
  for (const key of keys as unknown[]) {
    if (typeof key !== "string" || key === "" || key.length > MAX_NOTIFICATION_KEY_LENGTH) return NOTHING_READ;
    read.add(key);
  }
  return read;
}
