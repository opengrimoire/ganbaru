import { describe, expect, it } from "vitest";
import type { CollaborationCapability, ScopeRef } from "$lib/api/collaboration";
import type { CapabilityAnswer, ScopeChain } from "$lib/components/sharing/shared-scopes-model";
import {
  FULL_NOTES_PAGE_ACCESS,
  notesPageAccess,
  notesPageKnownRoots,
  notesPageRootsSettled,
  notesReadOnlyKeyAllowed,
  type NotesPageRootsRead,
} from "./page-access";

const ROOT: ScopeRef = { kind: "notes_page", rootKey: "root" };
const NONE = { edit: false, comment: false };

function guard(answers: Partial<Record<CollaborationCapability, CapabilityAnswer>>) {
  const seen: ScopeChain[] = [];
  const can = (chain: ScopeChain, capability: CollaborationCapability): CapabilityAnswer => {
    seen.push(chain);
    return answers[capability] ?? { state: "refused", reason: "not_granted" };
  };
  return { can, seen };
}

const ready = (roots: readonly ScopeRef[]): NotesPageRootsRead => ({ phase: "ready", roots });
const rereading = (previous: readonly ScopeRef[] | null, answered = previous !== null): NotesPageRootsRead => ({
  phase: "loading",
  token: 1,
  previous,
  answered,
});

describe("notesPageAccess", () => {
  it("gives a page of the personal space full access without asking the guard", () => {
    const { can, seen } = guard({});
    expect(notesPageAccess(ready([]), can)).toEqual(FULL_NOTES_PAGE_ACCESS);
    expect(seen).toEqual([]);
  });

  it("fails closed before any roots are read and after a failed read", () => {
    const { can } = guard({ edit_notes: { state: "allowed" }, comment: { state: "allowed" } });
    expect(notesPageAccess(null, can)).toEqual(NONE);
    expect(notesPageAccess(rereading(null), can)).toEqual(NONE);
    expect(notesPageAccess({ phase: "failed", failure: { message: "boom", detail: undefined } }, can)).toEqual(NONE);
  });

  it("keeps the roots last read for the page while they are read again", () => {
    const { can } = guard({ comment: { state: "allowed" } });
    expect(notesPageAccess(rereading([]), can)).toEqual(FULL_NOTES_PAGE_ACCESS);
    expect(notesPageAccess(rereading([ROOT]), can)).toEqual({ edit: false, comment: true });
    expect(notesPageKnownRoots(rereading([ROOT]))).toEqual([ROOT]);
    expect(notesPageKnownRoots({ phase: "failed", failure: { message: "boom", detail: undefined } })).toBeNull();
  });

  it("opens a shared page read-only with comments for a person who may only comment", () => {
    const { can, seen } = guard({ comment: { state: "allowed" } });
    expect(notesPageAccess(ready([ROOT]), can)).toEqual({ edit: false, comment: true });
    expect(seen).toEqual([[ROOT], [ROOT]]);
  });

  it("allows editing a shared page only when the guard allows it", () => {
    const { can } = guard({ edit_notes: { state: "allowed" }, comment: { state: "allowed" } });
    expect(notesPageAccess(ready([ROOT]), can)).toEqual(FULL_NOTES_PAGE_ACCESS);
  });

  it("refuses both while the guard does not know the shared list yet", () => {
    const { can } = guard({ edit_notes: { state: "unknown" }, comment: { state: "unknown" } });
    expect(notesPageAccess(ready([ROOT]), can)).toEqual(NONE);
  });
});

describe("notesPageRootsSettled", () => {
  it("holds a page only while its first roots read runs", () => {
    expect(notesPageRootsSettled(rereading(null, false))).toBe(false);
    expect(notesPageRootsSettled(ready([ROOT]))).toBe(true);
    expect(notesPageRootsSettled(rereading([ROOT]))).toBe(true);
  });

  it("never holds a page on a failed or missing read, or on a retry after a failure", () => {
    expect(notesPageRootsSettled({ phase: "failed", failure: { message: "boom", detail: undefined } })).toBe(true);
    expect(notesPageRootsSettled(null)).toBe(true);
    expect(notesPageRootsSettled(rereading(null, true))).toBe(true);
  });
});

describe("notesReadOnlyKeyAllowed", () => {
  const key = (value: string, modifiers: Partial<Record<"ctrlKey" | "metaKey" | "altKey", boolean>> = {}) => ({
    key: value, ctrlKey: false, metaKey: false, altKey: false, ...modifiers,
  });

  it("lets moving, selecting, and leaving through", () => {
    for (const value of ["ArrowUp", "ArrowLeft", "End", "PageDown", "Tab", "Escape", "Shift"]) {
      expect(notesReadOnlyKeyAllowed(key(value))).toBe(true);
    }
  });

  it("lets copy and select all through with either command key", () => {
    expect(notesReadOnlyKeyAllowed(key("c", { ctrlKey: true }))).toBe(true);
    expect(notesReadOnlyKeyAllowed(key("A", { metaKey: true }))).toBe(true);
  });

  it("refuses typing, deleting, new lines, and editing shortcuts", () => {
    for (const value of ["a", "/", " ", "Enter", "Backspace", "Delete"]) {
      expect(notesReadOnlyKeyAllowed(key(value))).toBe(false);
    }
    for (const value of ["v", "x", "z", "y", "b", "d"]) {
      expect(notesReadOnlyKeyAllowed(key(value, { ctrlKey: true }))).toBe(false);
    }
    expect(notesReadOnlyKeyAllowed(key("c", { ctrlKey: true, altKey: true }))).toBe(false);
  });

  it("lets Enter and Space activate a button or link, but not with a modifier or other keys", () => {
    expect(notesReadOnlyKeyAllowed(key("Enter"), true)).toBe(true);
    expect(notesReadOnlyKeyAllowed(key(" "), true)).toBe(true);
    expect(notesReadOnlyKeyAllowed(key("Enter", { ctrlKey: true }), true)).toBe(false);
    expect(notesReadOnlyKeyAllowed(key("Backspace"), true)).toBe(false);
    expect(notesReadOnlyKeyAllowed(key("a"), true)).toBe(false);
  });
});
