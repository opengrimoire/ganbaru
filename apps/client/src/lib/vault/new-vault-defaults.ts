/**
 * The content a new vault starts with. It is ordinary content: the user can rename, reorder, or delete it, and it is
 * created once, named in the language the app shows while the vault is set up, so a vault that was already in use,
 * restored, or copied from another device never gets it again.
 */

/** A set of default content that is created as a whole. */
export type NewVaultDefaults = "quick-note-tags" | "music-playlists";

const PENDING_KEY_PREFIXES: Readonly<Record<NewVaultDefaults, string>> = Object.freeze({
  "quick-note-tags": "ganbaru.quick-notes-default-tags.v1:",
  "music-playlists": "ganbaru.music-default-playlists.v1:",
});
const ALL_DEFAULTS: readonly NewVaultDefaults[] = ["quick-note-tags", "music-playlists"];
const PENDING = "pending";

type ReadableStorage = Pick<Storage, "getItem">;
type WritableStorage = Pick<Storage, "setItem" | "removeItem">;

/** The window's storage, or undefined where it is unavailable. */
export function newVaultDefaultsStorage(): Storage | undefined {
  try {
    return typeof window === "undefined" ? undefined : window.localStorage;
  } catch {
    return undefined;
  }
}

/** Marks all default content as still to be created in `vaultId`, right after the vault itself is created. */
export function markNewVaultDefaultsPending(storage: WritableStorage | undefined, vaultId: string): void {
  for (const defaults of ALL_DEFAULTS) {
    try {
      storage?.setItem(`${PENDING_KEY_PREFIXES[defaults]}${vaultId}`, PENDING);
    } catch (error) {
      console.warn(`Could not remember the default ${defaults} for the new vault:`, error);
    }
  }
}

/** Forgets that default content is still to be created in `vaultId`, when the vault did not start over after all. */
export function clearNewVaultDefaultsPending(storage: WritableStorage | undefined, vaultId: string): void {
  for (const defaults of ALL_DEFAULTS) clearPending(storage, defaults, vaultId);
}

function clearPending(storage: WritableStorage | undefined, defaults: NewVaultDefaults, vaultId: string): void {
  try {
    storage?.removeItem(`${PENDING_KEY_PREFIXES[defaults]}${vaultId}`);
  } catch (error) {
    console.warn(`Could not clear the pending default ${defaults}:`, error);
  }
}

/** Whether `defaults` are still to be created in `vaultId`. */
export function newVaultDefaultsPending(
  storage: ReadableStorage | undefined,
  defaults: NewVaultDefaults,
  vaultId: string,
): boolean {
  try {
    return storage?.getItem(`${PENDING_KEY_PREFIXES[defaults]}${vaultId}`) === PENDING;
  } catch (error) {
    console.warn(`Could not read whether the default ${defaults} are pending:`, error);
    return false;
  }
}

/** How one set of default content is written. */
export interface NewVaultDefaultsSeeding<Item> {
  items: readonly Item[];
  create: (item: Item) => Promise<void>;
  /** Whether a failed create only found the item already there, which leaves it in place. */
  alreadyExists: (error: unknown) => boolean;
}

/**
 * Creates `defaults` in `vaultId` when they are still pending there, in order, and then forgets that they are. An item
 * that is already there counts as created. Any other failure keeps them pending, so the next start tries again, and is
 * reported to the console rather than stopping the app from opening.
 */
export async function createNewVaultDefaults<Item>(
  storage: (ReadableStorage & WritableStorage) | undefined,
  defaults: NewVaultDefaults,
  vaultId: string,
  seeding: NewVaultDefaultsSeeding<Item>,
): Promise<void> {
  if (!newVaultDefaultsPending(storage, defaults, vaultId)) return;
  try {
    for (const item of seeding.items) {
      try {
        await seeding.create(item);
      } catch (error) {
        if (!seeding.alreadyExists(error)) throw error;
      }
    }
  } catch (error) {
    console.warn(`Could not create the default ${defaults}; they will be tried again on the next start:`, error);
    return;
  }
  clearPending(storage, defaults, vaultId);
}
