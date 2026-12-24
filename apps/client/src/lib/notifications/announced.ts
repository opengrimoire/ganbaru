import { MAX_NOTIFICATION_KEY_LENGTH, type NotificationItem, type NotificationSource } from "./model";

/**
 * Which rows of the notifications list this device already announced with a desktop notification, kept pure so the
 * store only stores the value. Each key is announced once: a row is announced when one of its keys is new, so a row
 * that gains a key (another late change) is announced again, while a row that stays is not.
 */

/**
 * The sources announced from the list. Received invitations, finished joins, agent work, Chat messages, and Notes
 * mentions have desktop notifications of their own and stay out.
 */
export const ANNOUNCED_SOURCES = [
  "approval",
  "transfer",
  "contactRequest",
  "agentModel",
  "conflict",
  "authority",
  "backup",
  "appUpdate",
] as const satisfies readonly NotificationSource[];

export type AnnouncedSource = (typeof ANNOUNCED_SOURCES)[number];

/** The announced keys, and the sources whose rows were recorded once, so their rows from before stay silent. */
export interface Announced {
  keys: ReadonlySet<string>;
  sources: ReadonlySet<AnnouncedSource>;
}

/** Version of the stored value; a stored value of another version reads as nothing recorded. */
const ANNOUNCED_STORE_VERSION = 1;
/** Most keys kept; the oldest are dropped first. */
export const MAX_ANNOUNCED_KEYS = 512;

export const NOTHING_ANNOUNCED: Announced = { keys: new Set(), sources: new Set() };

/** The localStorage key of one vault's announced rows. */
export function announcedStorageKey(vaultId: string): string {
  return `ganbaru:notifications-announced:${vaultId}`;
}

function isAnnouncedSource(source: string): source is AnnouncedSource {
  return (ANNOUNCED_SOURCES as readonly string[]).includes(source);
}

function sourceOfKey(key: string): string {
  return key.slice(0, key.indexOf(":"));
}

/** The result of one announcement pass: the rows to announce now and what to store. */
export interface AnnouncementPass {
  announce: NotificationItem[];
  announced: Announced;
}

/**
 * Finds the unread rows with a key not announced yet, and records every listed key of a ready source as announced,
 * read rows included, so reading a row first keeps it silent. A source recorded for the first time on this device
 * records its rows without announcing them, so rows from before stay silent. A source that did not finish loading
 * keeps its keys, since an empty list then says nothing. Returns the same `announced` when nothing changes.
 *
 * @param announced What was recorded before.
 * @param items Every listed notification, preview rows excluded.
 * @param readySources Sources whose list is complete now.
 * @param isUnread Whether the person has not read a row yet.
 * @param heldKeys Keys a ready source cannot judge now, which stay recorded.
 */
export function announcementPass(
  announced: Announced,
  items: readonly NotificationItem[],
  readySources: ReadonlySet<NotificationSource>,
  isUnread: (item: NotificationItem) => boolean,
  heldKeys: ReadonlySet<string> = new Set(),
): AnnouncementPass {
  const ready = ANNOUNCED_SOURCES.filter((source) => readySources.has(source));
  const listed = items.filter(
    (item): item is NotificationItem & { source: AnnouncedSource } =>
      isAnnouncedSource(item.source) && readySources.has(item.source),
  );
  const announce = listed.filter(
    (item) => announced.sources.has(item.source)
      && isUnread(item)
      && item.keys.some((key) => !announced.keys.has(key)),
  );
  const listedKeys = listed.flatMap((item) => item.keys).filter((key) => key.length <= MAX_NOTIFICATION_KEY_LENGTH);
  const readySet: ReadonlySet<string> = new Set(ready);
  const listedSet = new Set(listedKeys);
  const kept = [...announced.keys].filter((key) => (
    !readySet.has(sourceOfKey(key)) || listedSet.has(key) || heldKeys.has(key)
  ));
  const keys = [...new Set([...kept, ...listedKeys])];
  const sources = new Set([...announced.sources, ...ready]);
  const unchanged = keys.length === announced.keys.size
    && keys.every((key) => announced.keys.has(key))
    && sources.size === announced.sources.size;
  if (unchanged) return { announce, announced };
  return {
    announce,
    announced: { keys: new Set(keys.slice(Math.max(0, keys.length - MAX_ANNOUNCED_KEYS))), sources },
  };
}

/** The stored form of the announced rows. */
export function serializeAnnounced(announced: Announced): string {
  return JSON.stringify({
    version: ANNOUNCED_STORE_VERSION,
    keys: [...announced.keys],
    sources: [...announced.sources],
  });
}

/** Reads the stored rows; anything malformed, oversized, or of another version reads as nothing recorded. */
export function parseAnnounced(raw: string | null): Announced {
  if (raw === null) return NOTHING_ANNOUNCED;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return NOTHING_ANNOUNCED;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return NOTHING_ANNOUNCED;
  const { version, keys, sources } = value as Record<string, unknown>;
  if (version !== ANNOUNCED_STORE_VERSION || !Array.isArray(keys) || !Array.isArray(sources)) return NOTHING_ANNOUNCED;
  if (keys.length > MAX_ANNOUNCED_KEYS || sources.length > ANNOUNCED_SOURCES.length) return NOTHING_ANNOUNCED;
  const keySet = new Set<string>();
  for (const key of keys as unknown[]) {
    if (typeof key !== "string" || key === "" || key.length > MAX_NOTIFICATION_KEY_LENGTH) return NOTHING_ANNOUNCED;
    keySet.add(key);
  }
  const sourceSet = new Set<AnnouncedSource>();
  for (const source of sources as unknown[]) {
    if (typeof source !== "string" || !isAnnouncedSource(source)) return NOTHING_ANNOUNCED;
    sourceSet.add(source);
  }
  return { keys: keySet, sources: sourceSet };
}
