import { describe, expect, it } from "vitest";
import {
  appNavigationShortcut,
  formatShortcut,
  hasOnlyShortcutModifier,
  hasShortcutModifier,
  isApplePlatform,
  isNewItemShortcut,
  isFindShortcut,
  isNewQuickNoteShortcut,
  isSidebarToggleShortcut,
  menuDigitIndex,
  shortcutParts,
  typedSearchText,
} from "./keyboard-shortcuts";

describe("keyboard shortcuts", () => {
  it("detects Apple platforms from navigator-style platform strings", () => {
    expect(isApplePlatform("MacIntel")).toBe(true);
    expect(isApplePlatform("iPad")).toBe(true);
    expect(isApplePlatform("Linux x86_64")).toBe(false);
    expect(isApplePlatform("Win32")).toBe(false);
  });

  it("formats the primary modifier for the current platform", () => {
    expect(formatShortcut("Mod + Shift + T", "Linux x86_64")).toBe("Ctrl + Shift + T");
    expect(formatShortcut("Mod + Shift + T", "MacIntel")).toBe("Cmd + Shift + T");
    expect(shortcutParts("Mod + Enter", "MacIntel")).toEqual(["Cmd", "Enter"]);
  });

  it("matches the platform primary modifier", () => {
    const ctrlEvent = {
      altKey: false,
      ctrlKey: true,
      metaKey: false,
      shiftKey: false,
    };
    const metaEvent = {
      altKey: false,
      ctrlKey: false,
      metaKey: true,
      shiftKey: false,
    };

    expect(hasShortcutModifier(ctrlEvent, "Linux x86_64")).toBe(true);
    expect(hasShortcutModifier(metaEvent, "Linux x86_64")).toBe(false);
    expect(hasShortcutModifier(ctrlEvent, "MacIntel")).toBe(false);
    expect(hasShortcutModifier(metaEvent, "MacIntel")).toBe(true);
  });

  it("matches exact modifier combinations", () => {
    expect(
      hasOnlyShortcutModifier(
        { altKey: false, ctrlKey: true, metaKey: false, shiftKey: true },
        { shift: true },
        "Linux x86_64",
      ),
    ).toBe(true);
    expect(
      hasOnlyShortcutModifier(
        { altKey: false, ctrlKey: true, metaKey: false, shiftKey: false },
        { shift: true },
        "Linux x86_64",
      ),
    ).toBe(false);
  });
});

describe("app navigation shortcuts", () => {
  const key = (overrides: Partial<Parameters<typeof appNavigationShortcut>[0]>) => ({
    key: "Tab", code: "Tab", altKey: false, ctrlKey: false, metaKey: false,
    shiftKey: false, isComposing: false, ...overrides,
  });

  it("accepts numbered tabs and both directions of tab navigation", () => {
    expect(appNavigationShortcut(key({ key: "3", code: "Digit3", altKey: true }))).toEqual({ type: "tab", index: 2 });
    expect(appNavigationShortcut(key({ key: "9", code: "Digit9", altKey: true }))).toEqual({ type: "tab", index: 8 });
    expect(appNavigationShortcut(key({ ctrlKey: true }))).toEqual({ type: "relative-tab", direction: 1 });
    expect(appNavigationShortcut(key({ ctrlKey: true, shiftKey: true }))).toEqual({ type: "relative-tab", direction: -1 });
    expect(appNavigationShortcut(key({ key: "ISO_Left_Tab", ctrlKey: true, shiftKey: true }))).toEqual({ type: "relative-tab", direction: -1 });
    expect(appNavigationShortcut(key({ key: ",", ctrlKey: true }))).toEqual({ type: "settings" });
    expect(appNavigationShortcut(key({ key: "PageUp", code: "PageUp", ctrlKey: true }))).toEqual({ type: "relative-tab", direction: -1 });
  });

  it("opens, reopens, and closes tabs with the primary modifier", () => {
    expect(appNavigationShortcut(key({ key: "t", code: "KeyT", ctrlKey: true }))).toEqual({ type: "new-tab" });
    expect(appNavigationShortcut(key({ key: "T", code: "KeyT", ctrlKey: true, shiftKey: true }))).toEqual({ type: "reopen-tab" });
    expect(appNavigationShortcut(key({ key: "w", code: "KeyW", ctrlKey: true }))).toEqual({ type: "close-tab" });
    expect(appNavigationShortcut(key({ key: "W", code: "KeyW", ctrlKey: true, shiftKey: true }))).toBeNull();
  });

  it("focuses the active tab's address field with F6 or the primary modifier and L", () => {
    expect(appNavigationShortcut(key({ key: "F6", code: "F6" }))).toEqual({ type: "address" });
    expect(appNavigationShortcut(key({ key: "l", code: "KeyL", ctrlKey: true }))).toEqual({ type: "address" });
    expect(appNavigationShortcut(key({ key: "F6", code: "F6", shiftKey: true }))).toBeNull();
    expect(appNavigationShortcut(key({ key: "L", code: "KeyL", ctrlKey: true, shiftKey: true }))).toBeNull();
  });

  it("reloads the active tab with F5 or the primary modifier and R", () => {
    expect(appNavigationShortcut(key({ key: "F5", code: "F5" }))).toEqual({ type: "reload-tab" });
    expect(appNavigationShortcut(key({ key: "r", code: "KeyR", ctrlKey: true }))).toEqual({ type: "reload-tab" });
    expect(appNavigationShortcut(key({ key: "F5", code: "F5", ctrlKey: true }))).toBeNull();
    expect(appNavigationShortcut(key({ key: "R", code: "KeyR", ctrlKey: true, shiftKey: true }))).toBeNull();
  });

  it("leaves typing, indentation, composition, and AltGr to the focused editor", () => {
    for (const event of [
      key({}), key({ shiftKey: true }), key({ ctrlKey: true, isComposing: true }),
      key({ key: "3", code: "Digit3", altKey: true, ctrlKey: true }),
      key({ key: "t", code: "KeyT", altKey: true, ctrlKey: true }),
      key({ key: "b", code: "KeyB", ctrlKey: true }),
    ]) expect(appNavigationShortcut(event)).toBeNull();
  });
});

describe("menuDigitIndex", () => {
  const key = (overrides: Partial<Parameters<typeof menuDigitIndex>[0]>): Parameters<typeof menuDigitIndex>[0] => ({
    key: "1", code: "Digit1", altKey: false, ctrlKey: false, metaKey: false,
    shiftKey: false, isComposing: false, ...overrides,
  });

  it("numbers rows from 1 through 9, then 0 for the tenth, by typed or physical digit", () => {
    expect(menuDigitIndex(key({ key: "0", code: "Digit0" }))).toBe(9);
    expect(menuDigitIndex(key({ key: "à", code: "Digit0", shiftKey: true }))).toBe(9);
    expect(menuDigitIndex(key({ key: "0", code: "Numpad0" }))).toBe(9);
    expect(menuDigitIndex(key({}))).toBe(0);
    expect(menuDigitIndex(key({ key: "9", code: "Digit9" }))).toBe(8);
    expect(menuDigitIndex(key({ key: "&", code: "Digit1", shiftKey: true }))).toBe(0);
    expect(menuDigitIndex(key({ key: "4", code: "Numpad4" }))).toBe(3);
  });

  it("ignores letters, modified keys, and composition", () => {
    for (const event of [
      key({ key: "a", code: "KeyA" }),
      key({ ctrlKey: true }), key({ altKey: true }), key({ metaKey: true }), key({ isComposing: true }),
    ]) expect(menuDigitIndex(event)).toBeNull();
  });
});

describe("isNewItemShortcut", () => {
  const key = (overrides: Partial<Parameters<typeof isNewItemShortcut>[0]>): Parameters<typeof isNewItemShortcut>[0] => ({
    key: "n", altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, isComposing: false, ...overrides,
  });

  it("matches the platform modifier with N in either case", () => {
    expect(isNewItemShortcut(key({ ctrlKey: true }), "Linux x86_64")).toBe(true);
    expect(isNewItemShortcut(key({ key: "N", ctrlKey: true }), "Win32")).toBe(true);
    expect(isNewItemShortcut(key({ metaKey: true }), "MacIntel")).toBe(true);
  });

  it("ignores the other platform's modifier, extra modifiers, other keys, and composition", () => {
    for (const event of [
      key({ metaKey: true }), key({}), key({ ctrlKey: true, shiftKey: true }), key({ ctrlKey: true, altKey: true }),
      key({ key: "m", ctrlKey: true }), key({ ctrlKey: true, isComposing: true }),
    ]) expect(isNewItemShortcut(event, "Linux x86_64")).toBe(false);
  });
});

describe("isNewQuickNoteShortcut", () => {
  const key = (overrides: Partial<Parameters<typeof isNewQuickNoteShortcut>[0]>): Parameters<typeof isNewQuickNoteShortcut>[0] => ({
    key: "q", altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, isComposing: false, ...overrides,
  });

  it("matches the platform modifier with Q in either case", () => {
    expect(isNewQuickNoteShortcut(key({ ctrlKey: true }), "Linux x86_64")).toBe(true);
    expect(isNewQuickNoteShortcut(key({ key: "Q", ctrlKey: true }), "Win32")).toBe(true);
  });

  it("ignores extra modifiers, other keys, and composition", () => {
    for (const event of [
      key({}), key({ ctrlKey: true, shiftKey: true }), key({ ctrlKey: true, altKey: true }),
      key({ key: "n", ctrlKey: true }), key({ ctrlKey: true, isComposing: true }),
    ]) expect(isNewQuickNoteShortcut(event, "Linux x86_64")).toBe(false);
  });
});

describe("search keys", () => {
  const key = (overrides: Partial<Parameters<typeof typedSearchText>[0]>): Parameters<typeof typedSearchText>[0] => ({
    key: "f", altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, isComposing: false, ...overrides,
  });

  it("opens the search with the platform modifier and F only", () => {
    expect(isFindShortcut(key({ ctrlKey: true }), "Linux x86_64")).toBe(true);
    expect(isFindShortcut(key({ metaKey: true }), "MacIntel")).toBe(true);
    for (const event of [key({}), key({ ctrlKey: true, shiftKey: true }), key({ ctrlKey: true, isComposing: true })]) {
      expect(isFindShortcut(event, "Linux x86_64")).toBe(false);
    }
  });

  it("starts a search with the characters keys type, and with a dead key's accent left out", () => {
    expect(typedSearchText(key({}))).toBe("f");
    expect(typedSearchText(key({ key: "Ñ", shiftKey: true }))).toBe("Ñ");
    expect(typedSearchText(key({ key: "@", ctrlKey: true, altKey: true }))).toBe("@");
    expect(typedSearchText(key({ key: "Dead" }))).toBe("");
  });

  it("starts no search with Space, named keys, shortcuts, or a composition", () => {
    for (const event of [
      key({ key: " " }), key({ key: "Enter" }), key({ key: "ArrowUp" }), key({ key: "F1" }),
      key({ ctrlKey: true }), key({ altKey: true }), key({ metaKey: true }), key({ isComposing: true }),
    ]) expect(typedSearchText(event)).toBeNull();
  });
});

describe("isSidebarToggleShortcut", () => {
  const key = (overrides: Partial<Parameters<typeof isSidebarToggleShortcut>[0]>): Parameters<typeof isSidebarToggleShortcut>[0] => ({
    key: "B", altKey: false, ctrlKey: false, metaKey: false, shiftKey: true, isComposing: false, ...overrides,
  });

  it("matches the platform modifier with Shift and B in either case", () => {
    expect(isSidebarToggleShortcut(key({ ctrlKey: true }), "Linux x86_64")).toBe(true);
    expect(isSidebarToggleShortcut(key({ key: "b", ctrlKey: true }), "Win32")).toBe(true);
    expect(isSidebarToggleShortcut(key({ metaKey: true }), "MacIntel")).toBe(true);
  });

  it("leaves bold without Shift, extra modifiers, other keys, and composition alone", () => {
    for (const event of [
      key({ ctrlKey: true, shiftKey: false }), key({ metaKey: true }), key({ ctrlKey: true, altKey: true }),
      key({ key: "N", ctrlKey: true }), key({ ctrlKey: true, isComposing: true }), key({}),
    ]) expect(isSidebarToggleShortcut(event, "Linux x86_64")).toBe(false);
  });
});
