import { describe, expect, it } from "vitest";
import {
  applyNotesPeopleEdit,
  isValidNotesPeopleValue,
  NOTES_PEOPLE_MAX_ENTRIES,
  NOTES_PERSON_NAME_MAX_CHARS,
  notesPeopleGroupName,
  notesPeopleHolders,
  notesPeopleTypedNames,
  notesPeopleWire,
  notesPersonEntryName,
  notesPersonGroupKey,
  readNotesPeopleEntries,
  readNotesPersonEntry,
  sameNotesPeopleEntries,
  type NotesPersonEntry,
} from "./people";

const ALICE = `person:${"A".repeat(32)}`;
const BOB = `person:${"B".repeat(32)}`;
const AGENT = `agent:${"a".repeat(32)}`;
const fallback = { person: "Unknown person", agent: "Removed agent" };
const names: Record<string, string> = { [ALICE]: "Alice", [AGENT]: "Reviewer" };
const lookup = (id: string) => names[id] ?? null;

function many(count: number): NotesPersonEntry[] {
  return Array.from({ length: count }, (_, index) => ({ kind: "outside" as const, name: `Guest ${index}` }));
}

describe("reading People entries", () => {
  it("reads people and agents by id only, typed names, and imported entries", () => {
    expect(readNotesPeopleEntries([{ id: ALICE }, { id: AGENT }, { name: "Dana" }, { id: "csv-7", name: "Eve" }, { id: "csv-8" }])).toEqual([
      { kind: "member", id: ALICE },
      { kind: "agent", id: AGENT },
      { kind: "outside", name: "Dana" },
      { kind: "imported", id: "csv-7", name: "Eve" },
      { kind: "imported", id: "csv-8", name: null },
    ]);
  });

  it("refuses a person or agent reference that carries a copied name", () => {
    expect(readNotesPersonEntry({ id: ALICE, name: "Alice" })).toBeNull();
    expect(readNotesPersonEntry({ id: AGENT, name: "Reviewer" })).toBeNull();
  });

  it("refuses untrimmed, blank, overlong, and control character names", () => {
    expect(readNotesPersonEntry({ name: " Dana" })).toBeNull();
    expect(readNotesPersonEntry({ name: "" })).toBeNull();
    expect(readNotesPersonEntry({ name: "x".repeat(NOTES_PERSON_NAME_MAX_CHARS + 1) })).toBeNull();
    expect(readNotesPersonEntry({ name: "x".repeat(NOTES_PERSON_NAME_MAX_CHARS) })).toEqual({ kind: "outside", name: "x".repeat(NOTES_PERSON_NAME_MAX_CHARS) });
    expect(readNotesPersonEntry({ name: "Da\nna" })).toBeNull();
    expect(readNotesPersonEntry({ name: "Dana", extra: true })).toBeNull();
  });

  it("keeps the readable entries when one is broken and reads a non-list as empty", () => {
    expect(readNotesPeopleEntries([{ id: 3 }, "Dana", { name: "Dana" }])).toEqual([{ kind: "outside", name: "Dana" }]);
    expect(readNotesPeopleEntries({ name: "Dana" })).toEqual([]);
  });
});

describe("People value rules", () => {
  it("accepts up to the entry limit and refuses one more", () => {
    expect(isValidNotesPeopleValue(many(NOTES_PEOPLE_MAX_ENTRIES))).toBe(true);
    expect(isValidNotesPeopleValue(many(NOTES_PEOPLE_MAX_ENTRIES + 1))).toBe(false);
  });

  it("refuses the same id or typed name twice but lets a typed name match an imported id", () => {
    expect(isValidNotesPeopleValue([{ kind: "member", id: ALICE }, { kind: "member", id: ALICE }])).toBe(false);
    expect(isValidNotesPeopleValue([{ kind: "outside", name: "Dana" }, { kind: "outside", name: "Dana" }])).toBe(false);
    expect(isValidNotesPeopleValue([{ kind: "outside", name: "Dana" }, { kind: "imported", id: "Dana", name: null }])).toBe(true);
  });

  it("stores references by id only and imported entries as imported", () => {
    expect(notesPeopleWire([{ kind: "member", id: ALICE }, { kind: "outside", name: "Dana" }, { kind: "imported", id: "csv-7", name: "Eve" }, { kind: "imported", id: "csv-8", name: null }]))
      .toEqual([{ id: ALICE }, { name: "Dana" }, { id: "csv-7", name: "Eve" }, { id: "csv-8" }]);
  });

  it("offers people and agents to the picker as holders and typed names as outside names", () => {
    const entries: NotesPersonEntry[] = [{ kind: "member", id: ALICE }, { kind: "agent", id: AGENT }, { kind: "outside", name: "Dana" }, { kind: "imported", id: "csv-7", name: "Dana" }, { kind: "imported", id: "csv-8", name: null }];
    expect(notesPeopleHolders(entries)).toEqual([{ kind: "person", participantId: ALICE }, { kind: "agent", participantId: AGENT }]);
    expect(notesPeopleTypedNames(entries)).toEqual(["Dana", "csv-8"]);
  });
});

describe("applying a picker edit", () => {
  const base: NotesPersonEntry[] = [{ kind: "member", id: ALICE }];

  it("adds a person, an agent, or a trimmed typed name last", () => {
    expect(applyNotesPeopleEdit(base, { kind: "member", personId: BOB, action: "assign" })).toEqual([...base, { kind: "member", id: BOB }]);
    expect(applyNotesPeopleEdit(base, { kind: "agent", agentId: AGENT, action: "assign" })).toEqual([...base, { kind: "agent", id: AGENT }]);
    expect(applyNotesPeopleEdit(base, { kind: "outside", name: "  Dana ", action: "assign" })).toEqual([...base, { kind: "outside", name: "Dana" }]);
  });

  it("does not repeat an entry, add a blank name, or pass the entry limit", () => {
    expect(applyNotesPeopleEdit(base, { kind: "member", personId: ALICE, action: "assign" })).toEqual(base);
    expect(applyNotesPeopleEdit(base, { kind: "outside", name: "   ", action: "assign" })).toEqual(base);
    const full = many(NOTES_PEOPLE_MAX_ENTRIES);
    expect(applyNotesPeopleEdit(full, { kind: "member", personId: BOB, action: "assign" })).toEqual(full);
  });

  it("removes an entry, and removing a typed name also removes the imported entries showing it", () => {
    const entries: NotesPersonEntry[] = [...base, { kind: "outside", name: "Dana" }, { kind: "imported", id: "csv-7", name: "Dana" }, { kind: "imported", id: "Dana", name: null }, { kind: "imported", id: "csv-9", name: "Eve" }];
    expect(applyNotesPeopleEdit(entries, { kind: "member", personId: ALICE, action: "unassign" })).toEqual(entries.slice(1));
    expect(applyNotesPeopleEdit(entries, { kind: "outside", name: "Dana", action: "unassign" })).toEqual([...base, { kind: "imported", id: "csv-9", name: "Eve" }]);
  });

  it("does not take an imported entry for a typed name when adding", () => {
    const entries: NotesPersonEntry[] = [{ kind: "imported", id: "csv-7", name: "Dana" }];
    expect(applyNotesPeopleEdit(entries, { kind: "outside", name: "Dana", action: "assign" })).toEqual([...entries, { kind: "outside", name: "Dana" }]);
  });

  it("compares values entry by entry and in order", () => {
    const entries: NotesPersonEntry[] = [{ kind: "member", id: ALICE }, { kind: "imported", id: "csv-7", name: "Eve" }];
    expect(sameNotesPeopleEntries(entries, [...entries])).toBe(true);
    expect(sameNotesPeopleEntries(entries, [...entries].reverse())).toBe(false);
    expect(sameNotesPeopleEntries(entries, [{ kind: "member", id: ALICE }, { kind: "imported", id: "csv-7", name: null }])).toBe(false);
    expect(sameNotesPeopleEntries([{ kind: "member", id: ALICE }], [{ kind: "agent", id: ALICE }])).toBe(false);
  });
});

describe("naming entries and groups", () => {
  it("names references from the current labels and falls back by kind", () => {
    expect(notesPersonEntryName({ kind: "member", id: ALICE }, lookup, fallback)).toBe("Alice");
    expect(notesPersonEntryName({ kind: "member", id: BOB }, lookup, fallback)).toBe("Unknown person");
    expect(notesPersonEntryName({ kind: "agent", id: `agent:${"b".repeat(32)}` }, lookup, fallback)).toBe("Removed agent");
    expect(notesPersonEntryName({ kind: "imported", id: "csv-8", name: null }, lookup, fallback)).toBe("csv-8");
  });

  it("keys groups like the native side, with typed names prefixed", () => {
    expect(notesPersonGroupKey({ kind: "member", id: ALICE })).toBe(ALICE);
    expect(notesPersonGroupKey({ kind: "outside", name: "Dana" })).toBe("name:Dana");
    expect(notesPersonGroupKey({ kind: "imported", id: "csv-7", name: "Eve" })).toBe("csv-7");
  });

  it("names a group from the rows on screen or, without one, from its key", () => {
    const entries: NotesPersonEntry[] = [{ kind: "imported", id: "csv-7", name: "Eve" }];
    expect(notesPeopleGroupName("csv-7", entries, lookup, fallback)).toBe("Eve");
    expect(notesPeopleGroupName("name:Dana", [], lookup, fallback)).toBe("Dana");
    expect(notesPeopleGroupName(ALICE, [], lookup, fallback)).toBe("Alice");
    expect(notesPeopleGroupName(BOB, [], lookup, fallback)).toBe("Unknown person");
    expect(notesPeopleGroupName(AGENT, [], lookup, fallback)).toBe("Reviewer");
    expect(notesPeopleGroupName("csv-9", [], lookup, fallback)).toBe("csv-9");
  });
});
