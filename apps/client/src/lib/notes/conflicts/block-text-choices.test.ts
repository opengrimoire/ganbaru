import { describe, expect, it } from "vitest";
import type { NotesConflictVersion, NotesFieldConflict } from "$lib/api/notes/conflicts";
import {
  notesBlockTextUndoChange,
  notesKeptBlockConflict,
  notesReopenedBlockConflict,
  notesReopenedChoiceChange,
} from "./block-text-choices";

const device = { deviceId: "device-a", deviceLabel: "Phone", ownDevice: false };
const person = { name: "Ana", hue: 120, own: false };

function stored(content: string) {
  return { rich_text: [{ type: "text", plain_text: content }] };
}

function version(id: string, displayed: boolean, hasText = true): NotesConflictVersion {
  return {
    version: id,
    device,
    person,
    editedAtMs: 1,
    displayed,
    text: id,
    blockText: hasText ? { stored: stored(id), view: null } : null,
  };
}

function conflict(versions: NotesConflictVersion[]): NotesFieldConflict {
  return { target: "block_text", id: "block", versions, keepBoth: true };
}

const current = stored("current");

describe("block text conflict choices", () => {
  it("undoes a choice by restoring the replaced text and trashing the added blocks with the text they were added with", () => {
    const added = { blockId: "added", text: stored("other") };
    const outcome = { blockId: "block", before: stored("before"), after: stored("after"), inserted: [added] };
    expect(notesBlockTextUndoChange("page", outcome)).toEqual({
      pageId: "page",
      blockId: "block",
      expected: stored("after"),
      text: stored("before"),
      insert: [],
      trash: [added],
    });
  });

  it("reopens the card over the text the undo left", () => {
    const card = conflict([version("shown", true), version("other", false)]);
    const outcome = { blockId: "block", before: stored("before"), after: stored("after"), inserted: [] };
    const kept = notesKeptBlockConflict(card, { kind: "both" }, outcome);
    expect(kept).toMatchObject({ phase: "kept", choice: { kind: "both" } });
    expect(notesReopenedBlockConflict(card, { ...outcome, after: stored("restored") })).toEqual({
      phase: "reopened",
      conflict: card,
      current: stored("restored"),
    });
  });

  it("writes one chosen version over the current text", () => {
    const card = conflict([version("shown", true), version("other", false)]);
    expect(notesReopenedChoiceChange("page", card, current, { kind: "version", version: "other" })).toEqual({
      pageId: "page",
      blockId: "block",
      expected: current,
      trash: [],
      text: stored("other"),
      insert: [],
    });
  });

  it("keeps the displayed version and adds every other version after it in card order", () => {
    const card = conflict([version("second", false), version("shown", true), version("third", false)]);
    const change = notesReopenedChoiceChange("page", card, current, { kind: "both" });
    expect(change?.text).toEqual(stored("shown"));
    expect(change?.insert).toEqual([stored("second"), stored("third")]);
  });

  it("refuses a choice whose version has no stored text", () => {
    const card = conflict([version("shown", true), version("other", false, false)]);
    expect(notesReopenedChoiceChange("page", card, current, { kind: "version", version: "other" })).toBeNull();
    expect(notesReopenedChoiceChange("page", card, current, { kind: "version", version: "missing" })).toBeNull();
    expect(notesReopenedChoiceChange("page", card, current, { kind: "both" })).toBeNull();
    expect(notesReopenedChoiceChange("page", conflict([version("shown", true)]), current, { kind: "both" })).toBeNull();
  });
});
