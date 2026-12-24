import { describe, expect, it } from "vitest";
import { rebaseQuickNoteEdits, type QuickNoteEditableFields } from "./rebase";

function fields(overrides: Partial<QuickNoteEditableFields> = {}): QuickNoteEditableFields {
  return {
    title: "Plan",
    runs: [{ content: "Start", bold: false, italic: false, underline: false }],
    images: [],
    recordings: [],
    color: 1,
    background: null,
    tagId: null,
    pinned: false,
    ...overrides,
  };
}

function text(content: string, bold = false) {
  return [{ content, bold, italic: false, underline: false }];
}

describe("rebaseQuickNoteEdits", () => {
  it("keeps local edits and takes remote edits to other fields", () => {
    const result = rebaseQuickNoteEdits(
      fields(),
      fields({ runs: text("Start here") }),
      fields({ title: "Remote plan", pinned: true }),
    );
    expect(result).toEqual({
      kind: "rebased",
      fields: fields({ title: "Remote plan", pinned: true, runs: text("Start here") }),
    });
  });

  it("takes the canonical value when the editor changed nothing", () => {
    const result = rebaseQuickNoteEdits(fields(), fields(), fields({ color: 5, tagId: "tag-1" }));
    expect(result).toEqual({ kind: "rebased", fields: fields({ color: 5, tagId: "tag-1" }) });
  });

  it("accepts both sides making the same change", () => {
    const result = rebaseQuickNoteEdits(fields(), fields({ title: "Same" }), fields({ title: "Same" }));
    expect(result).toEqual({ kind: "rebased", fields: fields({ title: "Same" }) });
  });

  it("reports fields both sides changed differently", () => {
    const result = rebaseQuickNoteEdits(
      fields(),
      fields({ title: "Mine", runs: text("Local"), color: 3 }),
      fields({ title: "Theirs", runs: text("Remote"), pinned: true }),
    );
    expect(result).toEqual({ kind: "conflict", fields: ["title", "runs"] });
  });

  it("keeps a local background and reports backgrounds both sides changed", () => {
    expect(rebaseQuickNoteEdits(fields(), fields({ background: "clouds" }), fields({ title: "Remote" }))).toEqual({
      kind: "rebased",
      fields: fields({ background: "clouds", title: "Remote" }),
    });
    expect(rebaseQuickNoteEdits(fields(), fields({ background: "clouds" }), fields({ background: "stars" }))).toEqual({
      kind: "conflict",
      fields: ["background"],
    });
  });

  it("compares bodies after normalizing run boundaries", () => {
    const split = [
      { content: "Sta", bold: false, italic: false, underline: false },
      { content: "rt", bold: false, italic: false, underline: false },
    ];
    const result = rebaseQuickNoteEdits(fields(), fields({ runs: split }), fields({ runs: text("Remote") }));
    expect(result).toEqual({ kind: "rebased", fields: fields({ runs: text("Remote") }) });
  });

  it("treats a formatting change as a body change", () => {
    const result = rebaseQuickNoteEdits(fields(), fields({ runs: text("Start", true) }), fields({ runs: text("Remote") }));
    expect(result).toEqual({ kind: "conflict", fields: ["runs"] });
  });

  it("keeps local image edits and reports image lists both sides changed", () => {
    const first = { sha256: "a".repeat(64), contentType: "image/png" as const, byteSize: 10, width: 4, height: 3 };
    const second = { ...first, sha256: "b".repeat(64) };
    const third = { ...first, sha256: "c".repeat(64) };
    expect(rebaseQuickNoteEdits(fields(), fields({ images: [first] }), fields({ title: "Remote" })))
      .toEqual({ kind: "rebased", fields: fields({ title: "Remote", images: [first] }) });
    expect(rebaseQuickNoteEdits(fields({ images: [first, second] }), fields({ images: [second, first] }), fields({ images: [first, second, third] })))
      .toEqual({ kind: "conflict", fields: ["images"] });
    expect(rebaseQuickNoteEdits(fields(), fields({ images: [first] }), fields({ images: [{ ...first }] })))
      .toEqual({ kind: "rebased", fields: fields({ images: [first] }) });
  });

  it("keeps local recording edits and reports recording lists both sides changed", () => {
    const first = { sha256: "a".repeat(64), contentType: "audio/webm" as const, byteSize: 10, durationMs: 1_000 };
    const second = { ...first, sha256: "b".repeat(64) };
    expect(rebaseQuickNoteEdits(fields(), fields({ recordings: [first] }), fields({ title: "Remote" })))
      .toEqual({ kind: "rebased", fields: fields({ title: "Remote", recordings: [first] }) });
    expect(rebaseQuickNoteEdits(fields(), fields({ recordings: [first] }), fields({ recordings: [second] })))
      .toEqual({ kind: "conflict", fields: ["recordings"] });
    expect(rebaseQuickNoteEdits(fields(), fields({ recordings: [first] }), fields({ recordings: [{ ...first }] })))
      .toEqual({ kind: "rebased", fields: fields({ recordings: [first] }) });
    expect(rebaseQuickNoteEdits(fields({ recordings: [first] }), fields({ recordings: [first] }), fields({ recordings: [{ ...first, durationMs: 2_000 }] })))
      .toEqual({ kind: "rebased", fields: fields({ recordings: [{ ...first, durationMs: 2_000 }] }) });
  });
});
