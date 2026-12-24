import { describe, expect, it, vi } from "vitest";
import { createTextRichText } from "$lib/notes/rich-text/core";
import {
  NotesConflictError,
  mapNotesBlockText,
  mapNotesBlockTextOutcome,
  mapNotesMergedBlockText,
  mapNotesMismatchedValuePreview,
  mapNotesPageConflicts,
  mergeNotesBlockText,
  toNotesConflictError,
} from "./conflicts";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("Notes block text merges", () => {
  const group = (content: string) => ({ rich_text: [createTextRichText(content)] });

  it("sends each side encoded and returns the merged text group", async () => {
    invoke.mockReset().mockResolvedValue(JSON.stringify(group("1 two 3")));
    const merged = await mergeNotesBlockText(group("one two three"), group("1 two three"), group("one two 3"));
    expect(merged).toEqual(group("1 two 3"));
    expect(invoke).toHaveBeenCalledWith("notes_merge_block_text", {
      base: JSON.stringify(group("one two three")),
      left: JSON.stringify(group("1 two three")),
      right: JSON.stringify(group("one two 3")),
    });
  });

  it("returns null when the merge abstained", () => {
    expect(mapNotesMergedBlockText(null, ["rich_text"])).toBeNull();
  });

  it("rejects merged text that is not a text group of the same keys", () => {
    const keys = ["rich_text"];
    expect(() => mapNotesMergedBlockText(undefined, keys)).toThrow();
    expect(() => mapNotesMergedBlockText("{", keys)).toThrow();
    expect(() => mapNotesMergedBlockText("[]", keys)).toThrow();
    expect(() => mapNotesMergedBlockText("{}", keys)).toThrow();
    expect(() => mapNotesMergedBlockText(JSON.stringify({ rich_text: [{ type: "unknown" }] }), keys)).toThrow();
    expect(() => mapNotesMergedBlockText(JSON.stringify({ ...group("a"), color: "red" }), keys)).toThrow();
  });
});

const device = { deviceId: "device-a", deviceLabel: "Phone", ownDevice: false };
const person = { name: "Ana", hue: 120, own: false };

describe("Notes conflict mapping", () => {
  it("maps the conflicts of a page", () => {
    const read = mapNotesPageConflicts({
      pageId: "page-1",
      conflicts: [{
        target: "block_text",
        id: "block-1",
        versions: [
          { version: "ab", device, person, editedAtMs: 5, displayed: true, text: "Mine" },
          { version: "cd", device, person: { name: null, hue: null, own: false }, editedAtMs: 7, displayed: false, text: "Theirs" },
        ],
        keepBoth: true,
      }],
    });
    expect(read.pageId).toBe("page-1");
    expect(read.conflicts[0]?.target).toBe("block_text");
    expect(read.conflicts[0]?.keepBoth).toBe(true);
    expect(read.conflicts[0]?.versions.map((version) => version.blockText)).toEqual([null, null]);
    expect(read.conflicts[0]?.versions.map((version) => version.text)).toEqual(["Mine", "Theirs"]);
    expect(read.conflicts[0]?.versions.map((version) => version.person.name)).toEqual(["Ana", null]);
  });

  it("rejects a conflict without its keep both flag", () => {
    expect(() => mapNotesPageConflicts({
      pageId: "p",
      conflicts: [{ target: "page_title", id: "p", versions: [] }],
    })).toThrow();
  });

  it("rejects a version without a valid person", () => {
    const withPerson = (value: unknown) => () => mapNotesPageConflicts({
      pageId: "p",
      conflicts: [{ target: "page_title", id: "p", versions: [{ version: "a", device, person: value, editedAtMs: 1, displayed: true, text: "" }], keepBoth: false }],
    });
    expect(withPerson(undefined)).toThrow();
    expect(withPerson({ name: "Ana", hue: 360, own: false })).toThrow();
    expect(withPerson({ name: 3, hue: null, own: false })).toThrow();
    expect(withPerson({ name: null, hue: null })).toThrow();
  });

  it("rejects a target the native side does not define", () => {
    expect(() => mapNotesPageConflicts({
      pageId: "p",
      conflicts: [{ target: "page_icon", id: "p", versions: [], keepBoth: false }],
    })).toThrow("notes conflicts.conflicts[0].target has an unsupported value");
  });

  it("rejects a malformed read", () => {
    expect(() => mapNotesPageConflicts({ pageId: "p", conflicts: {} })).toThrow();
    expect(() => mapNotesPageConflicts({
      pageId: "p",
      conflicts: [{ target: "page_title", id: "p", versions: [{ version: "a", device, person, editedAtMs: -1, displayed: true, text: "" }], keepBoth: false }],
    })).toThrow();
    expect(() => mapNotesPageConflicts(null)).toThrow();
  });
});

const run = (content: string) => ({
  type: "text",
  plain_text: content,
  text: { content, link: null },
  annotations: { bold: true, italic: false, strikethrough: false, underline: false, code: false, color: "default" },
  href: null,
});

describe("Notes block text versions", () => {
  it("keeps the stored text and reads its formatted parts", () => {
    const stored = { rich_text: [run("Hi")], cells: [[run("a")], [run("b")]], caption: [run("Cap")] };
    const text = mapNotesBlockText(stored, "text");
    expect(text.stored).toEqual(stored);
    expect(text.view?.richText?.[0]?.annotations.bold).toBe(true);
    expect(text.view?.cells?.map((cell) => cell.map((part) => part.plain_text))).toEqual([["a"], ["b"]]);
    expect(text.view?.caption?.[0]?.plain_text).toBe("Cap");
  });

  it("reads missing parts as absent", () => {
    expect(mapNotesBlockText({ rich_text: [] }, "text").view).toEqual({ richText: [], cells: null, caption: null });
  });

  it("keeps a version whose parts are not valid rich text, without a view", () => {
    const text = mapNotesBlockText({ rich_text: [{ plain_text: 3 }] }, "text");
    expect(text.view).toBeNull();
    expect(text.stored).toEqual({ rich_text: [{ plain_text: 3 }] });
    expect(() => mapNotesBlockText("text", "text")).toThrow();
  });

  it("maps a block text outcome and rejects a malformed one", () => {
    const added = { blockId: "c", text: { rich_text: [run("y")] } };
    const outcome = { blockId: "b", before: { rich_text: [] }, after: { rich_text: [run("x")] }, inserted: [added] };
    expect(mapNotesBlockTextOutcome(outcome)).toEqual(outcome);
    expect(() => mapNotesBlockTextOutcome({ ...outcome, inserted: ["c"] })).toThrow();
    expect(() => mapNotesBlockTextOutcome({ ...outcome, inserted: [{ blockId: "c", text: null }] })).toThrow();
    expect(() => mapNotesBlockTextOutcome({ ...outcome, after: null })).toThrow();
  });
});

describe("Notes conflict errors", () => {
  it("turns known native codes into typed errors", () => {
    for (const code of ["resolved", "unfit", "changed", "failed"] as const) {
      const error = toNotesConflictError({ code, message: "text" });
      expect(error).toBeInstanceOf(NotesConflictError);
      expect(error).toMatchObject({ code, message: "text" });
    }
  });

  it("passes other rejections through", () => {
    const unknownCode = { code: "would_cycle", message: "text" };
    expect(toNotesConflictError(unknownCode)).toBe(unknownCode);
    expect(toNotesConflictError({ code: "failed", message: 3 })).toEqual({ code: "failed", message: 3 });
    expect(toNotesConflictError("plain")).toBe("plain");
  });
});

describe("Notes mismatched value previews", () => {
  it("reads whether converting drops data and refuses malformed previews", () => {
    expect(mapNotesMismatchedValuePreview({ conversionLosesData: true })).toEqual({ conversionLosesData: true });
    expect(() => mapNotesMismatchedValuePreview({ conversionLosesData: "yes" })).toThrow();
    expect(() => mapNotesMismatchedValuePreview(null)).toThrow();
  });
});
