import { describe, expect, it } from "vitest";
import { isSuperKey, systemShortcutKeys, systemShortcutOf, type SystemShortcut } from "./system-shortcut";

type Press = Parameters<typeof systemShortcutOf>[0];

function press(key: string, code: string, held: Partial<Press> = {}): Press {
  return { key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...held };
}

function shortcut(key: string, held: Partial<SystemShortcut> = {}): SystemShortcut {
  return { control: false, alt: false, shift: false, meta: false, key, ...held };
}

describe("systemShortcutOf", () => {
  it("names the space bar, digits, and function keys as the X keyboard does", () => {
    expect(systemShortcutOf(press(" ", "Space", { ctrlKey: true, altKey: true }), false))
      .toEqual(shortcut("space", { control: true, alt: true }));
    expect(systemShortcutOf(press("!", "Digit1", { altKey: true, shiftKey: true }), false))
      .toEqual(shortcut("1", { alt: true, shift: true }));
    expect(systemShortcutOf(press("F9", "F9", { ctrlKey: true }), false)).toEqual(shortcut("F9", { control: true }));
  });

  it("takes the letter of the layout rather than its place on a US keyboard", () => {
    expect(systemShortcutOf(press("A", "KeyQ", { ctrlKey: true, shiftKey: true }), false))
      .toEqual(shortcut("a", { control: true, shift: true }));
    expect(systemShortcutOf(press("ð", "KeyD", { ctrlKey: true, altKey: true }), false))
      .toEqual(shortcut("d", { control: true, alt: true }));
  });

  it("counts a held Super key that the event does not report", () => {
    expect(isSuperKey({ key: "Super" })).toBe(true);
    expect(systemShortcutOf(press("d", "KeyD"), true)).toEqual(shortcut("d", { meta: true }));
  });

  it("waits while the press cannot be a shortcut", () => {
    expect(systemShortcutOf(press("Control", "ControlLeft", { ctrlKey: true }), false)).toBeNull();
    expect(systemShortcutOf(press("d", "KeyD"), false)).toBeNull();
    expect(systemShortcutOf(press("D", "KeyD", { shiftKey: true }), false)).toBeNull();
    expect(systemShortcutOf(press("Tab", "Tab", { altKey: true }), false)).toBeNull();
  });
});

describe("systemShortcutKeys", () => {
  it("shows the modifiers first and the localized space bar", () => {
    expect(systemShortcutKeys(shortcut("space", { control: true, alt: true }), "Espacio", "Super")).toEqual(["Ctrl", "Alt", "Espacio"]);
    expect(systemShortcutKeys(shortcut("d", { meta: true, shift: true }), "Space", "Super")).toEqual(["Super", "Shift", "D"]);
    expect(systemShortcutKeys(shortcut("d", { meta: true }), "Space", "Win")).toEqual(["Win", "D"]);
  });
});
