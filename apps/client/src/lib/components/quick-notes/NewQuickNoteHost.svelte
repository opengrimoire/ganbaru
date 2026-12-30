<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { EventColor } from "$lib/calendar/types";
  import {
    archiveQuickNote,
    deleteQuickNotePermanently,
    restoreQuickNote,
    trashQuickNote,
    unarchiveQuickNote,
  } from "$lib/api/quick-notes";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { isNewQuickNoteShortcut } from "$lib/keyboard-shortcuts";
  import { activateIsolatingKeyboardLayer } from "$lib/modal-focus";
  import { createTagAmong } from "$lib/quick-notes/create-tag";
  import { preloadQuickNotesInitialSnapshot, readQuickNotesInitialSnapshot } from "$lib/quick-notes/initial-snapshot";
  import type { QuickNote, QuickNoteBackground, QuickNoteTag } from "$lib/quick-notes/types";
  import { publishQuickNotesChanged } from "$lib/quick-notes/window-sync";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import QuickNoteEditorModal from "./QuickNoteEditorModal.svelte";

  /**
   * The editor of a new Quick note over whatever the window shows, without the Quick notes panel. It stays mounted
   * while closed, so moving the note to the archive or Trash can still be undone.
   */
  let { open = $bindable() }: { open: boolean } = $props();

  type NoteMove = (request: { id: string; expectedRevision: number }) => Promise<QuickNote>;
  type Outcome =
    | { readonly kind: "moved"; readonly message: string; readonly note: QuickNote; readonly moveBack: NoteMove }
    | { readonly kind: "failed"; readonly message: string };

  const OUTCOME_SHOWN_MS = 5_000;

  const { t } = getLocalization();
  const theme = getTheme();
  const preferences = getPreferences();
  let editor = $state<ReturnType<typeof QuickNoteEditorModal> | null>(null);
  /** Whether one editor is giving its place to the next, which starts from an empty note. */
  let replacing = $state(false);
  let tags = $state<QuickNoteTag[]>([]);
  let deleteTarget = $state<QuickNote | null>(null);
  let outcome = $state.raw<Outcome | null>(null);

  $effect(() => {
    if (!open) return;
    untrack(() => {
      outcome = null;
      tags = readQuickNotesInitialSnapshot()?.tags ?? tags;
      void preloadQuickNotesInitialSnapshot()
        .then((snapshot) => { tags = snapshot.tags; })
        .catch((error: unknown) => console.warn("Quick note tags could not be loaded:", error));
    });
    return activateIsolatingKeyboardLayer(handleKeydown);
  });

  $effect(() => {
    if (!outcome) return;
    const timer = setTimeout(() => { outcome = null; }, OUTCOME_SHOWN_MS);
    return () => clearTimeout(timer);
  });

  /** Keeps the new note shortcut and Escape for the note, so neither reaches what is behind it. */
  function handleKeydown(event: KeyboardEvent): boolean {
    if (isNewQuickNoteShortcut(event)) {
      event.preventDefault();
      if (!event.repeat) void startAnother();
      return true;
    }
    return event.key === "Escape" && (editor?.handleEscape(event) ?? false);
  }

  /** Saves the open note and starts another. An empty note is already that. */
  async function startAnother(): Promise<void> {
    if (replacing || !editor || editor.isBlank() || !(await editor.settle())) return;
    replacing = true;
    await tick();
    replacing = false;
  }

  /** Saves the open note, returning whether the editor can close. */
  export async function settle(): Promise<boolean> {
    return editor ? editor.settle() : true;
  }

  function close(): void {
    open = false;
    deleteTarget = null;
  }

  async function createTag(name: string, color: EventColor, background: QuickNoteBackground | null): Promise<QuickNoteTag> {
    const result = await createTagAmong(tags, { name, color, background }, t);
    tags = result.tags;
    return result.created;
  }

  async function run<T>(action: () => Promise<T>): Promise<T | null> {
    try {
      return await action();
    } catch (error: unknown) {
      console.warn("Quick note change failed:", error);
      outcome = { kind: "failed", message: userErrorMessage(error, t("quickNotes.actionFailed")) };
      return null;
    } finally {
      publishQuickNotesChanged();
    }
  }

  /** Closes the editor and moves its note, offering to move it back. */
  async function moveNote(note: QuickNote, move: NoteMove, moveBack: NoteMove, message: string): Promise<void> {
    close();
    const moved = await run(() => move({ id: note.id, expectedRevision: note.revision }));
    if (moved) outcome = { kind: "moved", message, note: moved, moveBack };
  }

  function unarchiveNote(note: QuickNote): void {
    close();
    void run(() => unarchiveQuickNote({ id: note.id, expectedRevision: note.revision }));
  }

  function undoMove(): void {
    if (outcome?.kind !== "moved") return;
    const { note, moveBack } = outcome;
    outcome = null;
    void run(() => moveBack({ id: note.id, expectedRevision: note.revision }));
  }

  function confirmDelete(): void {
    const target = deleteTarget;
    close();
    if (target) void run(() => deleteQuickNotePermanently(target.id));
  }
</script>

{#if open && !replacing}
  <QuickNoteEditorModal
    bind:this={editor}
    note={null}
    {tags}
    defaultTagId={null}
    defaultColor={preferences.quickNotesDefaultColor}
    defaultBackground={preferences.quickNotesDefaultBackground}
    untaggedColor={preferences.quickNotesDefaultColor}
    onCreateTag={createTag}
    theme={theme.current}
    obscured={deleteTarget !== null}
    onClose={close}
    onSaved={() => undefined}
    onArchive={(note) => void moveNote(note, archiveQuickNote, unarchiveQuickNote, t("quickNotes.movedToArchive", 1))}
    onUnarchive={unarchiveNote}
    onTrash={(note) => void moveNote(note, trashQuickNote, restoreQuickNote, t("quickNotes.movedToTrash", 1))}
    onRestore={(note) => void moveNote(note, restoreQuickNote, trashQuickNote, t("quickNotes.restored", 1))}
    onDelete={(note) => { deleteTarget = note; }}
  />
{/if}

{#if open && deleteTarget}
  <ConfirmDialog
    title={t("quickNotes.deleteConfirmTitle", 1)}
    message={t("quickNotes.deleteConfirmMessage", 1)}
    confirmLabel={t("quickNotes.deleteConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDelete}
    onCancel={() => { deleteTarget = null; }}
  />
{/if}

{#if outcome}
  <ActionToast
    message={outcome.message}
    variant={outcome.kind === "failed" ? "error" : "default"}
    actionLabel={outcome.kind === "moved" ? t("quickNotes.action.undo") : undefined}
    undoes
    onAction={undoMove}
    onDismiss={() => { outcome = null; }}
  />
{/if}
