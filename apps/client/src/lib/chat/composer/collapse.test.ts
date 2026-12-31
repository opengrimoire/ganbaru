import { describe, expect, it } from "vitest";
import {
  composerCollapsed,
  composerFocusAfter,
  type ComposerCollapseState,
  type ComposerFocus,
  type ComposerFocusEvent,
} from "./collapse";

const idle: ComposerCollapseState = {
  collapsible: true,
  focusWithin: false,
  hasContent: false,
  optionSet: false,
  menuOpen: false,
  editing: false,
};

describe("composerCollapsed", () => {
  it("collapses an idle, empty, unfocused composer that may collapse", () => {
    expect(composerCollapsed(idle)).toBe(true);
  });

  it("never collapses a composer that is not collapsible", () => {
    expect(composerCollapsed({ ...idle, collapsible: false })).toBe(false);
  });

  it.each([
    ["focus is inside it", { focusWithin: true }],
    ["the draft has content", { hasContent: true }],
    ["a send option is set", { optionSet: true }],
    ["a menu is open", { menuOpen: true }],
    ["it edits a message", { editing: true }],
  ] satisfies [string, Partial<ComposerCollapseState>][])("stays open while %s", (_reason, change) => {
    expect(composerCollapsed({ ...idle, ...change })).toBe(false);
  });
});

describe("composerFocusAfter", () => {
  function after(...events: ComposerFocusEvent[]): ComposerFocus {
    return events.reduce<ComposerFocus>(composerFocusAfter, "away");
  }
  const tapped: ComposerFocusEvent = { kind: "entered", keyboardComing: true };

  it("opens with the keyboard a tap asked for", () => {
    expect(after(tapped)).toBe("awaiting-keyboard");
    expect(after(tapped, { kind: "keyboard-shown" })).toBe("within");
  });

  it("opens without a keyboard when none comes", () => {
    expect(after(tapped, { kind: "waited" })).toBe("within");
  });

  it("opens at once when no keyboard is coming", () => {
    expect(after({ kind: "entered", keyboardComing: false })).toBe("within");
  });

  it("rests when the user hides the keyboard and opens again when it returns", () => {
    const hidden: ComposerFocusEvent[] = [tapped, { kind: "keyboard-shown" }, { kind: "keyboard-hidden", typing: true }];
    expect(after(...hidden)).toBe("keyboard-hidden");
    expect(after(...hidden, { kind: "keyboard-shown" })).toBe("within");
  });

  it("stays open when the keyboard hides because the user pressed a tool", () => {
    expect(after(tapped, { kind: "keyboard-shown" }, { kind: "entered", keyboardComing: false }, { kind: "keyboard-hidden", typing: false })).toBe("within");
  });

  it("ignores a keyboard opened for another field and a wait that ends after the focus left", () => {
    expect(after({ kind: "keyboard-shown" })).toBe("away");
    expect(after(tapped, { kind: "left" }, { kind: "waited" })).toBe("away");
  });
});
