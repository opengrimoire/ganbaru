import { notesMentionTargetKey } from "$lib/notes/rich-text/mention-labels";
import type { NotesRichText } from "$lib/notes/types";

/**
 * The stored text of a block next to its on-screen text. An id-only mention shows a locally resolved
 * title on screen but stores no text, so comment anchors and suggestions, which replicate, are built from
 * the stored text and mapped back to on-screen offsets only for display.
 */
export interface NotesStoredTextMap {
  /** The block text as the backend stores it, with every id-only mention empty. */
  stored: string;
  /** Convert an on-screen offset to a stored offset; an offset inside a mention snaps to its edge. */
  toStored(displayOffset: number): number;
  /** Convert a stored offset to an on-screen offset, choosing the widest position at a mention. */
  toDisplay(storedOffset: number, edge: "start" | "end"): number;
}

interface TextSpan {
  displayStart: number;
  displayLength: number;
  storedStart: number;
  storedLength: number;
}

/** Map between the on-screen and stored text of rich text. */
export function notesStoredTextMap(items: readonly NotesRichText[]): NotesStoredTextMap {
  const spans: TextSpan[] = [];
  let displayEnd = 0;
  let storedEnd = 0;
  let stored = "";
  for (const item of items) {
    const storedText = notesMentionTargetKey(item) !== null ? "" : item.plain_text;
    spans.push({
      displayStart: displayEnd,
      displayLength: item.plain_text.length,
      storedStart: storedEnd,
      storedLength: storedText.length,
    });
    stored += storedText;
    displayEnd += item.plain_text.length;
    storedEnd += storedText.length;
  }
  return {
    stored,
    toStored(displayOffset) {
      const offset = Math.max(0, Math.min(displayOffset, displayEnd));
      for (const span of spans) {
        if (offset > span.displayStart + span.displayLength) continue;
        return span.storedStart + Math.min(offset - span.displayStart, span.storedLength);
      }
      return storedEnd;
    },
    toDisplay(storedOffset, edge) {
      const offset = Math.max(0, Math.min(storedOffset, storedEnd));
      let found: number | null = null;
      for (const span of spans) {
        if (offset < span.storedStart || offset > span.storedStart + span.storedLength) continue;
        const inside = span.storedLength === 0
          ? (edge === "start" ? 0 : span.displayLength)
          : offset - span.storedStart;
        const position = span.displayStart + inside;
        if (found === null || (edge === "start" ? position < found : position > found)) found = position;
      }
      return found ?? displayEnd;
    },
  };
}
