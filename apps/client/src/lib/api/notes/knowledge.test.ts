import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { parseNotesMoveSpaces } from "./knowledge";

const crossing = {
  from: [{ kind: "notes_page", rootKey: "root" }],
  to: [],
  leaving: { title: "Team plans", otherPeople: 3 },
  entering: null,
  verdict: "allowed",
  sharedSubpages: [],
};

describe("parseNotesMoveSpaces", () => {
  it("reads a move that stays in its space as null", () => {
    expect(parseNotesMoveSpaces(null)).toBeNull();
  });

  it("reads both sides, the verdict, and the shared subpages", () => {
    expect(parseNotesMoveSpaces(crossing)).toEqual(crossing);
    const refused = {
      ...crossing,
      leaving: { title: null, otherPeople: 0 },
      verdict: "sharedSubpages",
      sharedSubpages: [{ pageId: "inner", title: null }],
    };
    expect(parseNotesMoveSpaces(refused)).toEqual(refused);
  });

  it("rejects an unknown root kind, verdict, or a missing field so the drop fails closed", () => {
    expect(() => parseNotesMoveSpaces({ ...crossing, from: [{ kind: "calendar", rootKey: "x" }] })).toThrow();
    expect(() => parseNotesMoveSpaces({ ...crossing, verdict: "maybe" })).toThrow();
    expect(() => parseNotesMoveSpaces({ ...crossing, leaving: { title: "x", otherPeople: -1 } })).toThrow();
    expect(() => parseNotesMoveSpaces({ from: [], to: [] })).toThrow();
    expect(() => parseNotesMoveSpaces(undefined)).toThrow();
  });
});
