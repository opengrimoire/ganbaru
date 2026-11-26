import { describe, expect, it } from "vitest";
import type { CollaborationCapability, ScopeRef } from "$lib/api/collaboration";
import type { CapabilityAnswer, ScopeChain } from "$lib/components/sharing/shared-scopes-model";
import { FULL_NOTES_PAGE_ACCESS, notesPageAccess, notesReadOnlyKeyAllowed, type NotesPageRootsState } from "./page-access";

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

const ready = (roots: readonly ScopeRef[], pageId = "page"): NotesPageRootsState => ({ phase: "ready", pageId, roots });

describe("notesPageAccess", () => {
  it("gives a page of the personal space full access without asking the guard", () => {
    const { can, seen } = guard({});
    expect(notesPageAccess(ready([]), "page", can)).toEqual(FULL_NOTES_PAGE_ACCESS);
    expect(seen).toEqual([]);
  });

  it("fails closed before the roots are read, after a failed read, and for a read made for another page", () => {
    const { can } = guard({ edit_notes: { state: "allowed" }, comment: { state: "allowed" } });
    expect(notesPageAccess(null, "page", can)).toEqual(NONE);
    expect(notesPageAccess({ phase: "loading", pageId: "page", token: 1 }, "page", can)).toEqual(NONE);
    expect(notesPageAccess({ phase: "failed", pageId: "page", failure: { message: "boom", detail: undefined } }, "page", can)).toEqual(NONE);
    expect(notesPageAccess(ready([], "other"), "page", can)).toEqual(NONE);
  });

  it("opens a shared page read-only with comments for a person who may only comment", () => {
    const { can, seen } = guard({ comment: { state: "allowed" } });
    expect(notesPageAccess(ready([ROOT]), "page", can)).toEqual({ edit: false, comment: true });
    expect(seen).toEqual([[ROOT], [ROOT]]);
  });

  it("allows editing a shared page only when the guard allows it", () => {
    const { can } = guard({ edit_notes: { state: "allowed" }, comment: { state: "allowed" } });
    expect(notesPageAccess(ready([ROOT]), "page", can)).toEqual(FULL_NOTES_PAGE_ACCESS);
  });

  it("refuses both while the guard does not know the shared list yet", () => {
    const { can } = guard({ edit_notes: { state: "unknown" }, comment: { state: "unknown" } });
    expect(notesPageAccess(ready([ROOT]), "page", can)).toEqual(NONE);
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
