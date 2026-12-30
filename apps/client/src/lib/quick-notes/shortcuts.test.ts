import { describe, expect, it } from "vitest";
import { quickNoteArrowStep, quickNoteKeyAction, quickNoteReorderStep } from "./shortcuts";

const LINUX = "Linux x86_64";
const MAC = "MacIntel";

function key(name: string, options: Partial<KeyboardEventInit> = {}) {
  return {
    key: name,
    code: options.code ?? "",
    altKey: options.altKey ?? false,
    ctrlKey: options.ctrlKey ?? false,
    metaKey: options.metaKey ?? false,
    shiftKey: options.shiftKey ?? false,
    isComposing: options.isComposing ?? false,
  };
}

describe("quickNoteKeyAction", () => {
  it("reads the plain keys only without modifiers", () => {
    expect(quickNoteKeyAction(key("Enter"), LINUX)).toBe("open");
    expect(quickNoteKeyAction(key("Delete"), LINUX)).toBe("trash");
    expect(quickNoteKeyAction(key("Delete", { shiftKey: true }), LINUX)).toBeNull();
    expect(quickNoteKeyAction(key("Delete", { ctrlKey: true }), LINUX)).toBeNull();
    expect(quickNoteKeyAction(key("d"), LINUX)).toBeNull();
  });

  it("reads the letters with the platform modifier alone, also with Caps Lock", () => {
    expect(quickNoteKeyAction(key("d", { ctrlKey: true }), LINUX)).toBe("archive");
    expect(quickNoteKeyAction(key("D", { ctrlKey: true }), LINUX)).toBe("archive");
    expect(quickNoteKeyAction(key("d", { metaKey: true }), MAC)).toBe("archive");
    expect(quickNoteKeyAction(key("d", { ctrlKey: true }), MAC)).toBeNull();
    expect(quickNoteKeyAction(key("d", { ctrlKey: true, shiftKey: true }), LINUX)).toBeNull();
    expect(quickNoteKeyAction(key("d", { ctrlKey: true, altKey: true }), LINUX)).toBeNull();
    expect(quickNoteKeyAction(key("t", { ctrlKey: true }), LINUX)).toBe("tag");
    expect(quickNoteKeyAction(key("r", { ctrlKey: true }), LINUX)).toBe("reminder");
  });

  it("reads the checklist key by its place, because Shift changes its character per layout", () => {
    expect(quickNoteKeyAction(key("(", { ctrlKey: true, shiftKey: true, code: "Digit8" }), LINUX)).toBe("checklist");
    expect(quickNoteKeyAction(key("*", { ctrlKey: true, shiftKey: true, code: "Digit8" }), LINUX)).toBe("checklist");
  });

  it("leaves a key of an active composition alone", () => {
    expect(quickNoteKeyAction(key("Enter", { isComposing: true }), LINUX)).toBeNull();
  });
});

describe("arrow keys", () => {
  it("step between notes, wider with Shift", () => {
    expect(quickNoteArrowStep(key("ArrowLeft"))).toEqual({ direction: "left", extend: false });
    expect(quickNoteArrowStep(key("ArrowDown", { shiftKey: true }))).toEqual({ direction: "down", extend: true });
    expect(quickNoteArrowStep(key("ArrowDown", { ctrlKey: true }))).toBeNull();
    expect(quickNoteArrowStep(key("a"))).toBeNull();
  });

  it("reorder only with Alt", () => {
    expect(quickNoteReorderStep(key("ArrowUp", { altKey: true }))).toBe(-1);
    expect(quickNoteReorderStep(key("ArrowRight", { altKey: true }))).toBe(1);
    expect(quickNoteReorderStep(key("ArrowRight"))).toBeNull();
    expect(quickNoteArrowStep(key("ArrowRight", { altKey: true }))).toBeNull();
  });
});
