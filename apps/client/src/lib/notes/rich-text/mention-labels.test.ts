import { beforeEach, describe, expect, it } from "vitest";
import { parseNotesRichTextArray } from "$lib/notes/validation/rich-text";
import {
  clearNotesMentionLabels,
  rememberNotesMentionLabel,
  stripNotesMentionLabels,
} from "./mention-labels";

const PAGE_ID = "11111111-1111-4111-8111-111111111111";
const PERSON_ID = "person:AbCdEfGhIjKlMnOpQrStUvWxYz012345";

function annotations() {
  return {
    bold: false,
    italic: false,
    strikethrough: false,
    underline: false,
    code: false,
    color: "default",
  };
}

function pageMention(plainText: string) {
  return {
    type: "mention",
    mention: { type: "page", page: { id: PAGE_ID } },
    annotations: annotations(),
    plain_text: plainText,
    href: null,
  };
}

function userMention(plainText: string) {
  return {
    type: "mention",
    mention: { type: "user", user: { object: "user", id: PERSON_ID } },
    annotations: annotations(),
    plain_text: plainText,
    href: null,
  };
}

describe("id-only mention labels", () => {
  beforeEach(() => clearNotesMentionLabels());

  it("renders an unresolvable page as No access with no title", () => {
    const [item] = parseNotesRichTextArray([pageMention("")], "rich_text");
    expect(item?.plain_text).toBe("No access");
  });

  it("renders an unresolvable person as Unknown person", () => {
    const [item] = parseNotesRichTextArray([userMention("")], "rich_text");
    expect(item?.plain_text).toBe("Unknown person");
  });

  it("resolves a title from local data and ignores the stored text", () => {
    rememberNotesMentionLabel("page", PAGE_ID, "Local title");
    const [item] = parseNotesRichTextArray([pageMention("Remote title")], "rich_text");
    expect(item?.plain_text).toBe("Local title");
  });

  it("empties id-only mention text and keeps date mention text when writing", () => {
    const date = {
      type: "mention",
      mention: { type: "date", date: { start: "2026-01-01", end: null, time_zone: null } },
      annotations: annotations(),
      plain_text: "Jan 1",
      href: null,
    };
    const stripped = stripNotesMentionLabels({
      rich_text: [pageMention("Secret"), userMention("Alice"), date],
    });
    expect(stripped.rich_text.map((item) => item.plain_text)).toEqual(["", "", "Jan 1"]);
  });
});
