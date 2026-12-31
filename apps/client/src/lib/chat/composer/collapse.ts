/** What decides whether a collapsible Chat composer rests as a single row. */
export interface ComposerCollapseState {
  /** Whether this composer may collapse at all, which only the phone shell allows. */
  collapsible: boolean;
  /** Whether focus is in the editor or one of the composer's controls. */
  focusWithin: boolean;
  /** Whether the draft has text, references, or attachments. */
  hasContent: boolean;
  /** Whether a send option is set, such as a schedule or sharing a reply to the channel. */
  optionSet: boolean;
  /** Whether a menu, picker, or panel of the composer is open, or it takes dictation. */
  menuOpen: boolean;
  /** Whether the composer edits a message that was already written. */
  editing: boolean;
}

/**
 * Return whether a composer rests as a single row with only its first tool and its main button: it collapses only when nothing
 * in it needs the room, so a draft, a chosen option, an open menu, or an edit in progress keeps it open.
 */
export function composerCollapsed(state: ComposerCollapseState): boolean {
  return state.collapsible
    && !state.focusWithin
    && !state.hasContent
    && !state.optionSet
    && !state.menuOpen
    && !state.editing;
}

/** How long the composer waits for the soft keyboard before it opens without one, such as with a hardware keyboard. */
export const COMPOSER_KEYBOARD_WAIT_MS = 500;

/**
 * Where the focus is for a composer that opens together with the soft keyboard:
 *
 * - `away`: outside the composer.
 * - `awaiting-keyboard`: in the editor, before the keyboard it asked for arrives.
 * - `within`: in the composer, which is open.
 * - `keyboard-hidden`: still in the editor after the user hid the keyboard, so the composer may rest again.
 */
export type ComposerFocus = "away" | "awaiting-keyboard" | "within" | "keyboard-hidden";

/** What moves a composer to another {@link ComposerFocus}. */
export type ComposerFocusEvent =
  | {
    kind: "entered";
    /** Whether the focused element makes the soft keyboard open and the keyboard is still hidden. */
    keyboardComing: boolean;
  }
  | { kind: "left" }
  | { kind: "keyboard-shown" }
  | {
    kind: "keyboard-hidden";
    /** Whether the focus is in a text and not on one of the composer's buttons. */
    typing: boolean;
  }
  | { kind: "waited" };

/**
 * Return the focus after `event`. Opening waits for the keyboard, so the composer rises and grows in one movement
 * instead of growing first and rising later.
 */
export function composerFocusAfter(focus: ComposerFocus, event: ComposerFocusEvent): ComposerFocus {
  switch (event.kind) {
    case "entered":
      return event.keyboardComing && focus !== "within" ? "awaiting-keyboard" : "within";
    case "left":
      return "away";
    case "keyboard-shown":
      return focus === "away" ? "away" : "within";
    case "keyboard-hidden":
      return focus === "within" && event.typing ? "keyboard-hidden" : focus;
    case "waited":
      return focus === "awaiting-keyboard" ? "within" : focus;
  }
}
