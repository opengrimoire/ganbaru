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
