import {
  emptyFrecency,
  forgetPlace,
  parseFrecency,
  recordUse,
  serializeFrecency,
  type FrecencyState,
} from "./frecency";

/** Device-local key prefix of the search tab's frecency, one entry per vault. */
const FRECENCY_STORAGE_PREFIX = "ganbaru.search-tab-frecency";

/** The part of `Storage` the frecency store uses. */
export type FrecencyStorage = Pick<Storage, "getItem" | "setItem">;

function storageKey(vaultId: string): string {
  return `${FRECENCY_STORAGE_PREFIX}:${vaultId}`;
}

function browserStorage(): FrecencyStorage | null {
  return typeof localStorage === "undefined" ? null : localStorage;
}

/** Read a vault's frecency, or an empty one when none is stored or it cannot be read. */
export function readFrecency(vaultId: string, now: number, storage = browserStorage()): FrecencyState {
  if (!storage) return emptyFrecency();
  try {
    return parseFrecency(storage.getItem(storageKey(vaultId)), now);
  } catch (error) {
    console.warn("Failed to read search tab frecency:", error);
    return emptyFrecency();
  }
}

/**
 * Change a vault's stored frecency. The stored value is read again right before writing, so windows recording uses at
 * the same time do not drop each other's entries.
 */
function updateFrecency(
  vaultId: string,
  now: number,
  change: (state: FrecencyState) => FrecencyState,
  storage: FrecencyStorage | null,
): FrecencyState {
  const next = change(readFrecency(vaultId, now, storage));
  if (!storage) return next;
  try {
    storage.setItem(storageKey(vaultId), serializeFrecency(next));
  } catch (error) {
    console.warn("Failed to save search tab frecency:", error);
  }
  return next;
}

/** Record that a place was opened, with the text typed before picking it from a search. */
export function recordPlaceUse(
  vaultId: string,
  key: string,
  typed: string,
  now: number,
  storage = browserStorage(),
): FrecencyState {
  return updateFrecency(vaultId, now, (state) => recordUse(state, key, now, typed), storage);
}

/** Forget a place the person removed from the recents. */
export function forgetPlaceUse(vaultId: string, key: string, now: number, storage = browserStorage()): FrecencyState {
  return updateFrecency(vaultId, now, (state) => forgetPlace(state, key), storage);
}
