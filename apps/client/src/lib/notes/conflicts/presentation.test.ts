import { describe, expect, it } from "vitest";
import { NOTES_CONFLICT_TARGETS, type NotesConflictTarget, type NotesConflictVersion, type NotesFieldConflict } from "$lib/api/notes/conflicts";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import type { NotesBlock, NotesBlockUpdate } from "$lib/notes/types";
import {
  NOTES_CONFLICT_ERROR_MESSAGE_KEYS,
  notesBlockEditConflictView,
  notesBlockTextLine,
  notesBlockTextViewIsEmpty,
  notesBlockUpdateText,
  notesConflictErrorCanRetry,
  notesKeptVersion,
  notesFieldConflictTitleKey,
  notesPropertyNameById,
  notesThreadStatusIsResolved,
  orderNotesFieldConflicts,
  previewNotesConflictText,
} from "./presentation";

function text(content: string) {
  const annotations = { bold: false, italic: false, strikethrough: false, underline: false, code: false, color: "default" };
  return { type: "text", plain_text: content, text: { content, link: null }, annotations, href: null };
}

function paragraph(content: string): NotesBlockUpdate {
  return { type: "paragraph", paragraph: { rich_text: [text(content)], color: "default" } } as unknown as NotesBlockUpdate;
}

function canonical(content: string): NotesBlock {
  return { id: "block", ...paragraph(content) } as unknown as NotesBlock;
}

describe("notes block conflict text", () => {
  it("joins rich text runs into the block text", () => {
    const update = {
      type: "paragraph",
      paragraph: { rich_text: [text("Hello "), text("world")], color: "default" },
    } as unknown as NotesBlockUpdate;
    expect(notesBlockUpdateText(update)).toBe("Hello world");
  });

  it("separates table cells with tabs and ignores attributes", () => {
    const row = {
      type: "table_row",
      table_row: { cells: [[text("a")], [text("b"), text("c")]], color: "red" },
    } as unknown as NotesBlockUpdate;
    expect(notesBlockUpdateText(row)).toBe("a\tbc");
  });

  it("puts a caption on its own line after the main text", () => {
    const code = {
      type: "code",
      code: { rich_text: [text("let x = 1;")], caption: [text("Example")], language: "rust" },
    } as unknown as NotesBlockUpdate;
    expect(notesBlockUpdateText(code)).toBe("let x = 1;\nExample");
  });

  it("returns empty text for a block without a text group", () => {
    const divider = { type: "divider", divider: {} } as unknown as NotesBlockUpdate;
    expect(notesBlockUpdateText(divider)).toBe("");
  });

  it("cuts long text at the preview limit by characters, not code units", () => {
    expect(previewNotesConflictText("short", 10)).toBe("short");
    expect(previewNotesConflictText("😀😀😀😀", 2)).toBe("😀😀…");
  });
});

describe("notes block edit conflict view", () => {
  it("offers mine, theirs, and keep both for a block edited on both sides", () => {
    const view = notesBlockEditConflictView({
      blockId: "block",
      pageId: "page",
      kind: "text",
      mine: paragraph("Mine"),
      theirs: canonical("Theirs"),
    });
    expect(view).toMatchObject({
      blockId: "block",
      removed: false,
      mine: { text: "Mine" },
      theirs: { text: "Theirs" },
      choices: ["mine", "theirs", "both"],
    });
    expect(view.mine.view?.richText?.map((run) => run.plain_text)).toEqual(["Mine"]);
    expect(view.theirs?.view?.richText?.map((run) => run.plain_text)).toEqual(["Theirs"]);
  });

  it("shows a side without valid rich text as its plain text", () => {
    const broken = { type: "paragraph", paragraph: { rich_text: [{ plain_text: "Odd" }] } } as unknown as NotesBlockUpdate;
    const view = notesBlockEditConflictView({ blockId: "block", pageId: "page", kind: "text", mine: broken, theirs: canonical("Theirs") });
    expect(view.mine).toEqual({ text: "Odd", view: null });
  });

  it("offers restoring or discarding for a block removed elsewhere, without keep both", () => {
    const view = notesBlockEditConflictView({ blockId: "block", pageId: "page", kind: "removed", mine: paragraph("Mine"), theirs: null });
    expect(view.removed).toBe(true);
    expect(view.theirs).toBeNull();
    expect(view.choices).toEqual(["mine", "theirs"]);
  });

  it("treats a text conflict whose canonical block is gone as removed", () => {
    const view = notesBlockEditConflictView({ blockId: "block", pageId: "page", kind: "text", mine: paragraph("Mine"), theirs: null });
    expect(view.removed).toBe(true);
    expect(view.choices).not.toContain("both");
  });
});

const device = { deviceId: "device-a", deviceLabel: "Phone", ownDevice: false };
const person = { name: "Ana", hue: 120, own: false };

function fieldConflict(target: NotesConflictTarget, id: string, displayedFirst = true): NotesFieldConflict {
  const shown = { version: `${id}-shown`, device, person, editedAtMs: 1, displayed: true, text: "Shown", blockText: null };
  const other = { version: `${id}-other`, device, person, editedAtMs: 2, displayed: false, text: "Other", blockText: null };
  return { target, id, versions: displayedFirst ? [shown, other] : [other, shown], keepBoth: false };
}

describe("notes block text views", () => {
  const empty = { richText: null, cells: null, caption: null };

  it("reads a view without visible text as empty", () => {
    expect(notesBlockTextViewIsEmpty(empty)).toBe(true);
    expect(notesBlockTextViewIsEmpty({ ...empty, richText: [text("  ")] as never, cells: [[], [text("")]] as never })).toBe(true);
  });

  it("reads text in any part, and an equation, as visible", () => {
    expect(notesBlockTextViewIsEmpty({ ...empty, cells: [[], [text("b")]] as never })).toBe(false);
    expect(notesBlockTextViewIsEmpty({ ...empty, caption: [text("Caption")] as never })).toBe(false);
    const equation = { type: "equation", plain_text: "", equation: { expression: "x" }, annotations: {}, href: null };
    expect(notesBlockTextViewIsEmpty({ ...empty, richText: [equation] as never })).toBe(false);
  });

  it("offers a retry only for an unexpected failure", () => {
    expect(notesConflictErrorCanRetry("failed")).toBe(true);
    for (const code of ["resolved", "unfit", "changed"] as const) expect(notesConflictErrorCanRetry(code)).toBe(false);
  });
});

describe("surfaced Notes conflicts", () => {
  it("names every target except a property value, whose card names the property", () => {
    for (const target of NOTES_CONFLICT_TARGETS) {
      const key = notesFieldConflictTitleKey(target);
      if (target === "property_value") expect(key).toBeNull();
      else expect(key).toMatch(/^notes\.conflict\./);
    }
  });

  it("orders cards as the page shows its fields and blocks in page order", () => {
    const ordered = orderNotesFieldConflicts([
      fieldConflict("comment_body", "comment"),
      fieldConflict("block_text", "block-b"),
      fieldConflict("thread_status", "thread"),
      fieldConflict("block_text", "unknown-block"),
      fieldConflict("block_text", "block-a"),
      fieldConflict("property_value", "score"),
      fieldConflict("page_title", "page"),
    ], ["block-a", "block-b"]);
    expect(ordered.map((conflict) => conflict.id)).toEqual([
      "page",
      "score",
      "block-a",
      "block-b",
      "unknown-block",
      "thread",
      "comment",
    ]);
  });

  it("leads each card with the displayed version without changing the input", () => {
    const input = [fieldConflict("page_title", "page", false)];
    const [ordered] = orderNotesFieldConflicts(input);
    expect(ordered?.versions.map((version) => version.displayed)).toEqual([true, false]);
    expect(input[0]?.versions[0]?.displayed).toBe(false);
  });

  it("finds a property name by its id", () => {
    const properties = { Score: { id: "score", type: "number" }, Done: { id: "done" }, Broken: "text" };
    expect(notesPropertyNameById(properties, "done")).toBe("Done");
    expect(notesPropertyNameById(properties, "missing")).toBeNull();
  });

  it("reads only the resolved status as resolved", () => {
    expect(notesThreadStatusIsResolved("resolved")).toBe(true);
    expect(notesThreadStatusIsResolved("open")).toBe(false);
    expect(notesThreadStatusIsResolved("")).toBe(false);
  });
});

describe("notes conflict error messages", () => {
  const tEn: Translate = ((key, ...args) => translateFromPartialCatalog(en, key, ...args)) as Translate;
  const tEs: Translate = ((key, ...args) => translateFromPartialCatalog(es, key, ...args)) as Translate;
  const codes = ["resolved", "unfit", "changed", "failed"] as const;

  it("maps every resolution failure code to its own message", () => {
    expect(Object.keys(NOTES_CONFLICT_ERROR_MESSAGE_KEYS).sort()).toEqual([...codes].sort());
    expect(new Set(Object.values(NOTES_CONFLICT_ERROR_MESSAGE_KEYS)).size).toBe(codes.length);
  });

  it("has English and Spanish text for every code", () => {
    for (const code of codes) {
      const key = NOTES_CONFLICT_ERROR_MESSAGE_KEYS[code];
      const english = tEn(key);
      const spanish = tEs(key);
      expect(english).not.toBe(key);
      expect(spanish).not.toBe(key);
      expect(english.trim()).not.toBe("");
      expect(spanish).not.toBe(english);
    }
  });
});

describe("notes kept block text card", () => {
  const device = { deviceId: "device-a", deviceLabel: "Phone", ownDevice: false };
  const person = { name: "Ana", hue: 120, own: false };
  const version = (id: string, displayed: boolean): NotesConflictVersion => ({
    version: id,
    device,
    person,
    editedAtMs: 1,
    displayed,
    text: id,
    blockText: null,
  });
  const outcome = { blockId: "block", before: {}, after: {}, inserted: [] };

  it("names the chosen version, or the displayed one when every version was kept", () => {
    const shown = version("shown", true);
    const other = version("other", false);
    const conflict: NotesFieldConflict = { target: "block_text", id: "block", versions: [shown, other], keepBoth: true };
    expect(notesKeptVersion({ phase: "kept", conflict, choice: { kind: "version", version: "other" }, outcome })).toBe(other);
    expect(notesKeptVersion({ phase: "kept", conflict, choice: { kind: "both" }, outcome })).toBe(shown);
    expect(notesKeptVersion({ phase: "kept", conflict, choice: { kind: "version", version: "missing" }, outcome })).toBeNull();
  });

  it("reads one line of rich text, table cells, or a caption", () => {
    expect(notesBlockTextLine({ rich_text: [{ plain_text: "Two\nlines " }, { plain_text: " joined" }] })).toBe("Two lines joined");
    expect(notesBlockTextLine({ cells: [[{ plain_text: "A" }], [], [{ plain_text: "C" }]] })).toBe("A | C");
    expect(notesBlockTextLine({ caption: [{ plain_text: "Caption" }] })).toBe("Caption");
    expect(notesBlockTextLine({ rich_text: [{ plain_text: 3 }, "bad"] })).toBe("");
  });
});
