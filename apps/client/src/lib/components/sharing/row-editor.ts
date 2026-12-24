import type { UtcTimestamp } from "$lib/chat/contracts";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The one row menu the Share dialog has open at a time, with its end date submenu inside it. The dialog owns this
 * value, so opening a menu on one row closes whatever another row had open.
 */
export type RowEditorState = { kind: "none" } | { kind: "menu"; key: string };

/** What one row sees of the dialog's editor state. */
export type RowEditor = { kind: "none" } | { kind: "menu" };

export const NO_ROW_EDITOR: RowEditorState = { kind: "none" };

/** The part of the editor state that belongs to the row with `key`. */
export function rowEditorFor(state: RowEditorState, key: string): RowEditor {
  return state.kind === "menu" && state.key === key ? { kind: "menu" } : { kind: "none" };
}

/** The dialog state after the row with `key` asks for `editor`. */
export function withRowEditor(key: string, editor: RowEditor): RowEditorState {
  return editor.kind === "none" ? NO_ROW_EDITOR : { kind: "menu", key };
}

/** Closes the editor when its row left the list, so a later row with another key never inherits it. */
export function reconcileRowEditor(state: RowEditorState, keys: ReadonlySet<string>): RowEditorState {
  return state.kind !== "none" && !keys.has(state.key) ? NO_ROW_EDITOR : state;
}

/** What a row asks the dialog to do; the dialog confirms the destructive ones before sending them. */
export type RowAction =
  | { kind: "setLevel"; level: GrantableAccessLevel }
  | { kind: "setEndDate"; accessEndsAt: UtcTimestamp | null }
  | { kind: "remove" }
  | { kind: "withdraw" }
  | { kind: "transfer" };
