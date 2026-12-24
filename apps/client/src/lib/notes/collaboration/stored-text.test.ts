import { describe, expect, it } from "vitest";
import type { NotesRichText } from "$lib/notes/types";
import { notesCommentAnchorDraftFromRichText } from "./comments";
import { notesSuggestionDraftFromRichText } from "./suggestions";
import { notesStoredTextMap } from "./stored-text";

const TITLE = "Secret page title";

function text(plainText: string): NotesRichText {
  return {
    type: "text",
    text: { content: plainText, link: null },
    annotations: { bold: false, italic: false, strikethrough: false, underline: false, code: false, color: "default" },
    plain_text: plainText,
    href: null,
  } as NotesRichText;
}

function pageMention(plainText: string): NotesRichText {
  return {
    type: "mention",
    mention: { type: "page", page: { id: "11111111-1111-4111-8111-111111111111" } },
    annotations: { bold: false, italic: false, strikethrough: false, underline: false, code: false, color: "default" },
    plain_text: plainText,
    href: null,
  } as NotesRichText;
}

const items = [text("See "), pageMention(TITLE), text(" and more")];

describe("stored text of a block with mentions", () => {
  it("drops mention titles from the stored text", () => {
    const map = notesStoredTextMap(items);
    expect(map.stored).toBe("See  and more");
    expect(map.stored).not.toContain(TITLE);
  });

  it("maps on-screen offsets to stored offsets and back", () => {
    const map = notesStoredTextMap(items);
    const mentionEnd = "See ".length + TITLE.length;
    expect(map.toStored(mentionEnd + " and".length)).toBe("See  and".length);
    expect(map.toDisplay("See  and".length, "end")).toBe(mentionEnd + " and".length);
    expect(map.toDisplay("See ".length, "start")).toBe("See ".length);
    expect(map.toDisplay("See ".length, "end")).toBe(mentionEnd);
  });

  it("builds a comment anchor spanning a mention without the title", () => {
    const anchor = notesCommentAnchorDraftFromRichText(items, 0, "See ".length + TITLE.length + " and".length);
    expect(anchor).not.toBeNull();
    expect(anchor?.text).toBe("See  and");
    expect(JSON.stringify(anchor)).not.toContain(TITLE);
  });

  it("builds a suggestion draft without the title in any field", () => {
    const draft = notesSuggestionDraftFromRichText("block", items, 0, "See ".length + TITLE.length + " and".length);
    expect(draft?.original_text).toBe("See  and");
    expect(JSON.stringify(draft)).not.toContain(TITLE);
  });
});
