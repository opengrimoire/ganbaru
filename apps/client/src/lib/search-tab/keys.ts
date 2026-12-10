/** What a key pressed in the search tab's field does. */
export type SearchTabKeyAction =
  | { type: "move"; step: 1 | -1 }
  | { type: "edge"; edge: "first" | "last" }
  /** Pick the highlighted result, or the result at `index` when a digit named it. */
  | { type: "pick"; index: number | null }
  /** Search inside the highlighted result. */
  | { type: "scope-in" }
  /** Leave the innermost scope. */
  | { type: "scope-out" }
  | { type: "clear" }
  | { type: "close" }
  /** Let the field handle the key. */
  | { type: "none" };

/** The parts of a keyboard event the search tab reads. */
export interface SearchTabKey {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
}

/** The field's state when a key is pressed. */
export interface SearchTabFieldState {
  query: string;
  /** Whether the caret sits at the start of the field with nothing selected. */
  caretAtStart: boolean;
  /** Whether the caret sits at the end of the field with nothing selected. */
  caretAtEnd: boolean;
  /** Whether the search runs inside a scope. */
  scoped: boolean;
  /** Whether the highlighted result holds other places. */
  highlightHasChildren: boolean;
}

/** How many results a digit can pick: 1 to 9. */
export const SEARCH_TAB_DIGIT_PICKS = 9;

function digitIndex(key: string): number | null {
  if (key.length !== 1 || key < "1" || key > "9") return null;
  return Number(key) - 1;
}

/**
 * Map a key to what the search tab does. A digit picks a numbered result while the field is empty, so typing a digit
 * after any other character, including a leading space, searches for it. Alt and a digit pick at any time.
 */
export function searchTabKeyAction(event: SearchTabKey, field: SearchTabFieldState): SearchTabKeyAction {
  const command = event.ctrlKey || event.metaKey;
  const digit = digitIndex(event.key);
  if (digit !== null && !command && !event.shiftKey && (event.altKey || field.query === "")) {
    return { type: "pick", index: digit };
  }
  if (command || event.altKey) return { type: "none" };
  switch (event.key) {
    case "ArrowDown":
      return { type: "move", step: 1 };
    case "ArrowUp":
      return { type: "move", step: -1 };
    case "PageDown":
      return { type: "edge", edge: "last" };
    case "PageUp":
      return { type: "edge", edge: "first" };
    case "Enter":
      return { type: "pick", index: null };
    case "Escape":
      return field.query === "" ? { type: "close" } : { type: "clear" };
    case "Tab":
      if (event.shiftKey) return field.scoped ? { type: "scope-out" } : { type: "none" };
      return field.highlightHasChildren ? { type: "scope-in" } : { type: "none" };
    case "ArrowRight":
      return field.caretAtEnd && field.highlightHasChildren ? { type: "scope-in" } : { type: "none" };
    case "Backspace":
      return field.caretAtStart && field.scoped ? { type: "scope-out" } : { type: "none" };
    default:
      return { type: "none" };
  }
}
