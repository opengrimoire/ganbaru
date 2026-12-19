/** What a key pressed in the search tab's field does. */
export type SearchTabKeyAction =
  | { type: "move"; step: 1 | -1 }
  /** Pick the highlighted result. */
  | { type: "pick" }
  /** Take the inline completion into the field. */
  | { type: "complete" }
  | { type: "clear" }
  | { type: "close" }
  /** Keep the key from leaving the field, as Tab would. */
  | { type: "hold" }
  /** Let the field handle the key. */
  | { type: "none" };

/** The parts of a keyboard event the search tab reads. */
export interface SearchTabKey {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  isComposing?: boolean;
}

/** The field's state when a key is pressed. */
export interface SearchTabFieldState {
  query: string;
  /** Whether the caret sits at the end of the field with nothing selected. */
  caretAtEnd: boolean;
  /** Whether the top pick completes the query inline. */
  completion: boolean;
}

/**
 * Map a key to what the search tab does, as in a browser's address bar: Tab takes the inline completion, Enter opens
 * the highlighted result, and Up and Down highlight others. Keys with Ctrl, Alt, or Meta stay with the app's shortcuts.
 */
export function searchTabKeyAction(event: SearchTabKey, field: SearchTabFieldState): SearchTabKeyAction {
  if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return { type: "none" };
  switch (event.key) {
    case "ArrowDown":
      return { type: "move", step: 1 };
    case "ArrowUp":
      return { type: "move", step: -1 };
    case "Enter":
      return { type: "pick" };
    case "Escape":
      return field.query === "" ? { type: "close" } : { type: "clear" };
    case "Tab":
      return !event.shiftKey && field.completion ? { type: "complete" } : { type: "hold" };
    case "ArrowRight":
      return field.caretAtEnd && field.completion && !event.shiftKey ? { type: "complete" } : { type: "none" };
    default:
      return { type: "none" };
  }
}
