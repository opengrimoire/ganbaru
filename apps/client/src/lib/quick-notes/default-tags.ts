/**
 * The Quick notes tags a new vault starts with. They are ordinary tags: the user can rename, recolor, reorder, or delete
 * them, and they are created once, named in the language the app shows while the vault is set up, so a vault that was
 * already in use, restored, or copied from another device never gets them again.
 */

import type { EventColor } from "$lib/calendar/types";
import type { QuickNoteBackground } from "./types";

/** The default tags, by the keys of their localized names. */
export type QuickNoteDefaultTagKey = "ideas" | "quotes" | "journal";

/** A default tag: its name's key, its palette slot, and the background notes created in it start with, if any. */
export interface QuickNoteDefaultTag {
  key: QuickNoteDefaultTagKey;
  color: EventColor;
  background: QuickNoteBackground | null;
}

/** The default tags in the order the tag bar shows them. */
export const QUICK_NOTE_DEFAULT_TAGS: readonly QuickNoteDefaultTag[] = Object.freeze([
  { key: "ideas", color: 8, background: null },
  { key: "quotes", color: 26, background: null },
  { key: "journal", color: 23, background: "mind" },
]);

const PENDING_KEY_PREFIX = "ganbaru.quick-notes-default-tags.v1:";
const PENDING = "pending";

type ReadableStorage = Pick<Storage, "getItem">;
type WritableStorage = Pick<Storage, "setItem" | "removeItem">;

/** The window's storage, or undefined where it is unavailable. */
export function defaultTagsStorage(): Storage | undefined {
  try {
    return typeof window === "undefined" ? undefined : window.localStorage;
  } catch {
    return undefined;
  }
}

/** Marks the default tags as still to be created in `vaultId`, right after the vault itself is created. */
export function markDefaultQuickNoteTagsPending(storage: WritableStorage | undefined, vaultId: string): void {
  try {
    storage?.setItem(`${PENDING_KEY_PREFIX}${vaultId}`, PENDING);
  } catch (error) {
    console.warn("Could not remember the default Quick notes tags for the new vault:", error);
  }
}

/** Whether the default tags are still to be created in `vaultId`. */
export function defaultQuickNoteTagsPending(storage: ReadableStorage | undefined, vaultId: string): boolean {
  try {
    return storage?.getItem(`${PENDING_KEY_PREFIX}${vaultId}`) === PENDING;
  } catch (error) {
    console.warn("Could not read whether the default Quick notes tags are pending:", error);
    return false;
  }
}

/** What creating the default tags needs: a tag write, and the localized name of each tag. */
export interface DefaultQuickNoteTagsSeeding {
  create: (tag: QuickNoteDefaultTag, name: string) => Promise<void>;
  name: (key: QuickNoteDefaultTagKey) => string;
  /** Whether a failed create only found the tag's name already taken, which leaves that tag in place. */
  alreadyExists: (error: unknown) => boolean;
}

/**
 * Creates the default tags in `vaultId` when they are still pending there, in order, and then forgets that they are.
 * A tag whose name is already taken counts as created. Any other failure keeps them pending, so the next start tries
 * again, and is reported to the console rather than stopping the app from opening.
 */
export async function seedDefaultQuickNoteTags(
  storage: (ReadableStorage & WritableStorage) | undefined,
  vaultId: string,
  seeding: DefaultQuickNoteTagsSeeding,
): Promise<void> {
  if (!defaultQuickNoteTagsPending(storage, vaultId)) return;
  try {
    for (const tag of QUICK_NOTE_DEFAULT_TAGS) {
      try {
        await seeding.create(tag, seeding.name(tag.key));
      } catch (error) {
        if (!seeding.alreadyExists(error)) throw error;
      }
    }
  } catch (error) {
    console.warn("Could not create the default Quick notes tags; they will be tried again on the next start:", error);
    return;
  }
  try {
    storage?.removeItem(`${PENDING_KEY_PREFIX}${vaultId}`);
  } catch (error) {
    console.warn("Could not clear the pending default Quick notes tags:", error);
  }
}
