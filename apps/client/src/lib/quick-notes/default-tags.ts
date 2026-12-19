/** The Quick notes tags a new vault starts with. They are ordinary tags once created. */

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
