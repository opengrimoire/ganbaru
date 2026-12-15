import { describe, expect, it } from "vitest";
import { createNotesPageFixture } from "$lib/benchmark/bench-kit/fixtures/notes";
import type { NotesBlock, NotesPage } from "$lib/notes/types";
import { notesBlockSaveChangesDatabases } from "./change-scope";

const fixture = createNotesPageFixture({ blockCount: 4, childrenPerRoot: 1 });
const paragraph = fixture.blocks[1];
const page = fixture.loaded.page;
const rowPage: NotesPage = { ...page, parent: { type: "data_source_id", data_source_id: "source" } };

describe("notesBlockSaveChangesDatabases", () => {
  it("leaves database views alone for text in an ordinary page", () => {
    expect(notesBlockSaveChangesDatabases(paragraph, page)).toBe(false);
  });

  it("refreshes database views for text in a database row, whose last edited time they show", () => {
    expect(notesBlockSaveChangesDatabases(paragraph, rowPage)).toBe(true);
  });

  it.each(["child_page", "child_database"] as const)("refreshes database views for a %s block, whose title they show", (type) => {
    expect(notesBlockSaveChangesDatabases({ ...paragraph, type } as unknown as NotesBlock, page)).toBe(true);
  });

  it("counts a save as a change when the block or its page is not loaded", () => {
    expect(notesBlockSaveChangesDatabases(undefined, page)).toBe(true);
    expect(notesBlockSaveChangesDatabases(paragraph, null)).toBe(true);
  });
});
