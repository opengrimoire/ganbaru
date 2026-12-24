import { MAX_NOTIFICATION_KEY_LENGTH, type NotificationItem, type NotificationSource } from "./model";

/**
 * When this device first listed each notification that has no time of its own, such as an unsaved recovery kit or an
 * available update, so the row can still say when it appeared. Kept pure so the store only stores the value.
 */
export type FirstSeen = ReadonlyMap<string, number>;

/** Version of the stored times; a stored value of another version reads as nothing seen. */
const FIRST_SEEN_STORE_VERSION = 1;
/** Most rows remembered; the oldest are dropped first. */
export const MAX_FIRST_SEEN = 256;

const NOTHING_SEEN: FirstSeen = new Map();

/** The localStorage key of one vault's first-seen times. */
export function firstSeenStorageKey(vaultId: string): string {
  return `ganbaru:notifications-first-seen:${vaultId}`;
}

/**
 * Records the rows without a time that appear for the first time, and forgets the ones whose source no longer lists
 * them, returning the same map when nothing changes. A source that did not finish loading keeps its times.
 *
 * @param seen The remembered times.
 * @param items Every listed notification.
 * @param readySources Sources whose list is complete now.
 * @param nowMs The time a new row is first seen at.
 * @param heldKeys Keys a ready source cannot judge now, whose times stay.
 */
export function recordFirstSeen(
  seen: FirstSeen,
  items: readonly Pick<NotificationItem, "key" | "atMs">[],
  readySources: ReadonlySet<NotificationSource>,
  nowMs: number,
  heldKeys: ReadonlySet<string> = new Set(),
): FirstSeen {
  const timeless = new Set(items.filter((item) => item.atMs === null).map((item) => item.key));
  const ready: ReadonlySet<string> = readySources;
  const kept = [...seen].filter(([key]) => (
    timeless.has(key) || heldKeys.has(key) || !ready.has(key.slice(0, key.indexOf(":")))
  ));
  const added = [...timeless]
    .filter((key) => !seen.has(key) && key.length <= MAX_NOTIFICATION_KEY_LENGTH)
    .map((key): [string, number] => [key, nowMs]);
  if (added.length === 0 && kept.length === seen.size) return seen;
  const next = [...kept, ...added].sort(([, left], [, right]) => left - right);
  return new Map(next.slice(Math.max(0, next.length - MAX_FIRST_SEEN)));
}

/** Gives each row without a time of its own the time this device first listed it. */
export function withFirstSeen<T extends Pick<NotificationItem, "key" | "atMs">>(items: readonly T[], seen: FirstSeen): T[] {
  return items.map((item) => {
    if (item.atMs !== null) return item;
    const at = seen.get(item.key);
    return at === undefined ? item : { ...item, atMs: at };
  });
}

/** The stored form of the first-seen times. */
export function serializeFirstSeen(seen: FirstSeen): string {
  return JSON.stringify({ version: FIRST_SEEN_STORE_VERSION, entries: [...seen] });
}

/** Reads stored times; anything malformed, oversized, or of another version reads as nothing seen. */
export function parseFirstSeen(raw: string | null): FirstSeen {
  if (raw === null) return NOTHING_SEEN;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return NOTHING_SEEN;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return NOTHING_SEEN;
  const { version, entries } = value as Record<string, unknown>;
  if (version !== FIRST_SEEN_STORE_VERSION || !Array.isArray(entries) || entries.length > MAX_FIRST_SEEN) {
    return NOTHING_SEEN;
  }
  const seen = new Map<string, number>();
  for (const entry of entries as unknown[]) {
    if (!Array.isArray(entry) || entry.length !== 2) return NOTHING_SEEN;
    const [key, at] = entry as unknown[];
    if (typeof key !== "string" || key === "" || key.length > MAX_NOTIFICATION_KEY_LENGTH) return NOTHING_SEEN;
    if (typeof at !== "number" || !Number.isSafeInteger(at) || at < 0) return NOTHING_SEEN;
    seen.set(key, at);
  }
  return seen;
}
