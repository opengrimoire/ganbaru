import type { UtcTimestamp } from "$lib/chat/contracts";
import type { GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * The one row surface the Share dialog has open at a time: a row's action menu, or its inline end-date editor with
 * the date being typed. The dialog owns this value, so opening a menu on one row closes whatever another row had open.
 */
export type RowEditorState =
  | { kind: "none" }
  | { kind: "menu"; key: string }
  | { kind: "endDate"; key: string; draft: string };

/** What one row sees of the dialog's editor state. */
export type RowEditor = { kind: "none" } | { kind: "menu" } | { kind: "endDate"; draft: string };

export const NO_ROW_EDITOR: RowEditorState = { kind: "none" };

/** The part of the editor state that belongs to the row with `key`. */
export function rowEditorFor(state: RowEditorState, key: string): RowEditor {
  if (state.kind === "none" || state.key !== key) return { kind: "none" };
  return state.kind === "menu" ? { kind: "menu" } : { kind: "endDate", draft: state.draft };
}

/** The dialog state after the row with `key` asks for `editor`. */
export function withRowEditor(key: string, editor: RowEditor): RowEditorState {
  if (editor.kind === "none") return NO_ROW_EDITOR;
  return editor.kind === "menu" ? { kind: "menu", key } : { kind: "endDate", key, draft: editor.draft };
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
