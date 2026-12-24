import { invoke } from "@tauri-apps/api/core";
import { stripNotesMentionLabels } from "$lib/notes/rich-text/mention-labels";
import { publishNotesDatabaseChange } from "$lib/notes/database/window-sync";
import { applyNotesProjectHistoryMutationDeadline } from "$lib/notes/history/project-history-scheduler";

/** What a Notes mutation can change beyond its own result. */
export interface NotesMutationEffects {
  /** Whether database views can show the change; false leaves loaded views and their rows in place. */
  changesDatabases?: boolean;
}

/** Invoke a Notes mutation and apply its project-history checkpoint envelope. */
export async function invokeNotesMutation(
  command: string,
  args: Record<string, unknown>,
  effects: NotesMutationEffects = {},
): Promise<unknown> {
  const result = await invoke<unknown>(command, stripNotesMentionLabels(args));
  if (effects.changesDatabases ?? true) publishNotesDatabaseChange();
  if (typeof result !== "object" || result === null || Array.isArray(result)) {
    throw new Error(`${command} returned an invalid Notes mutation envelope`);
  }
  const record = result as Record<string, unknown>;
  if (!Object.hasOwn(record, "value") || !Object.hasOwn(record, "nextHistoryCheckpointAt")) {
    throw new Error(`${command} returned an invalid Notes mutation envelope`);
  }
  const deadline = record.nextHistoryCheckpointAt;
  if (deadline !== null && typeof deadline !== "string") {
    throw new Error(`${command} returned an invalid Notes history deadline`);
  }
  applyNotesProjectHistoryMutationDeadline(deadline);
  return record.value;
}

/** Whether a Notes write was refused because its canonical base changed after the caller read it. */
export function isNotesEditConflict(error: unknown): boolean {
  const message = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return message.startsWith("Notes edit conflict:");
}
