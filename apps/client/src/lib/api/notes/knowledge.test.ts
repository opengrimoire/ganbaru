import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { parseNotesMoveSpaces } from "./knowledge";

describe("parseNotesMoveSpaces", () => {
  it("reads a move that stays in its space as null", () => {
    expect(parseNotesMoveSpaces(null)).toBeNull();
  });

  it("reads the shared roots on each side, an empty side being the personal space", () => {
    expect(parseNotesMoveSpaces({ from: [{ kind: "notes_page", rootKey: "root" }], to: [] })).toEqual({
      from: [{ kind: "notes_page", rootKey: "root" }],
      to: [],
    });
  });

  it("rejects an unknown root kind or a missing side so the drop fails closed", () => {
    expect(() => parseNotesMoveSpaces({ from: [{ kind: "calendar", rootKey: "x" }], to: [] })).toThrow();
    expect(() => parseNotesMoveSpaces({ from: [] })).toThrow();
    expect(() => parseNotesMoveSpaces(undefined)).toThrow();
  });
});
