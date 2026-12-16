import {
  createWindowSyncEnvelope,
  isForeignWindowSyncEnvelope,
  isWindowSyncEnvelope,
} from "$lib/windows/sync";
import {
  emitWindowSync,
  listenWindowSync,
} from "$lib/windows/sync-transport";
import { listenSyncApplied } from "$lib/api/sync";
import { coalesceRefresh } from "$lib/sync/refresh-coalescer";
import {
  invalidateQuickNotesInitialSnapshot,
  patchQuickNotesInitialSnapshot,
  type QuickNotesResidentPatch,
} from "$lib/quick-notes/initial-snapshot";

const QUICK_NOTES_SYNC_EVENT = "quick-notes-window-sync";
/** Replicated table of the notes themselves. */
export const QUICK_NOTES_TABLE = "quick_notes";
/** Replicated tables whose changes refresh Quick notes. */
export const QUICK_NOTES_TABLES: ReadonlySet<string> = new Set([
  QUICK_NOTES_TABLE,
  "quick_note_tags",
  "quick_note_images",
  "quick_note_checklist_items",
  "quick_note_reminders",
]);

interface QuickNotesSyncPayload {
  kind: "data-changed";
}

function isPayload(value: unknown): value is QuickNotesSyncPayload {
  return typeof value === "object" && value !== null
    && (value as Record<string, unknown>).kind === "data-changed";
}

const localChangeListeners = new Set<() => void>();

/** Runs `onChange` after this window publishes a Quick notes change. */
export function onLocalQuickNotesChange(onChange: () => void): () => void {
  localChangeListeners.add(onChange);
  return () => {
    localChangeListeners.delete(onChange);
  };
}

/**
 * Tells this window's listeners and the other windows that Quick notes changed.
 *
 * @param patch - The saved change, when it keeps every note in its place, so resident views take it without a read;
 *   without one they are dropped and read again.
 */
export function publishQuickNotesChanged(patch?: QuickNotesResidentPatch): void {
  if (patch) patchQuickNotesInitialSnapshot(patch);
  else invalidateQuickNotesInitialSnapshot();
  for (const listener of localChangeListeners) listener();
  void emitWindowSync(
    QUICK_NOTES_SYNC_EVENT,
    createWindowSyncEnvelope<QuickNotesSyncPayload>({ kind: "data-changed" }),
  ).catch((error: unknown) => console.warn("Quick notes window sync failed", error));
}

/** Whether replicated changes to these tables affect Quick notes views. */
export function touchesQuickNotes(tables: readonly string[]): boolean {
  return tables.some((table) => QUICK_NOTES_TABLES.has(table));
}

/** Runs `onChange` after another window or an enrolled device changes Quick notes. */
export async function listenForQuickNotesChanges(onChange: () => void): Promise<() => void> {
  const changed = (): void => {
    invalidateQuickNotesInitialSnapshot();
    onChange();
  };
  const stopWindows = await listenWindowSync<unknown>(QUICK_NOTES_SYNC_EVENT, (event) => {
    const envelope = event.payload;
    if (!isWindowSyncEnvelope(envelope, isPayload) || !isForeignWindowSyncEnvelope(envelope)) return;
    changed();
  });
  // A catch-up applies a burst of notices; the first reloads at once and the rest fold into one more reload.
  const replicated = coalesceRefresh(changed, (error: unknown) => {
    console.warn("Quick notes reload after sync failed", error);
  });
  try {
    const stopReplicated = await listenSyncApplied((tables) => {
      if (touchesQuickNotes(tables)) replicated();
    });
    return () => {
      stopWindows();
      stopReplicated();
    };
  } catch (error: unknown) {
    stopWindows();
    throw error;
  }
}
