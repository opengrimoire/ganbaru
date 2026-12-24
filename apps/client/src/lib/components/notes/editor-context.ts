import { getContext, setContext } from "svelte";
import { useNotesWorkspace } from "$lib/stores/notes.svelte";
import type { NotesEditorStore } from "$lib/stores/notes/editor-session.svelte";
import { FULL_NOTES_PAGE_ACCESS, type NotesPageAccess } from "$lib/notes/pages/page-access";

const NOTES_EDITOR_CONTEXT = Symbol("notes-editor");
const NOTES_PAGE_ACCESS_CONTEXT = Symbol("notes-page-access");

/** Scope all block renderers and panels to their owning live editor session. */
export function provideNotesEditor(store: NotesEditorStore): void {
  setContext(NOTES_EDITOR_CONTEXT, store);
}

/** Standalone block renderers use the active workspace when no editor owns them. */
export function getNotesEditor(): NotesEditorStore {
  return getContext<NotesEditorStore | undefined>(NOTES_EDITOR_CONTEXT) ?? useNotesWorkspace();
}

/** Scope block renderers to the live access of the page their editor shows; `read` is called on every access. */
export function provideNotesPageAccess(read: () => NotesPageAccess): void {
  setContext(NOTES_PAGE_ACCESS_CONTEXT, read);
}

/** The access of the owning editor's page, read live, or full access for renderers that no editor owns. */
export function getNotesPageAccess(): () => NotesPageAccess {
  return getContext<(() => NotesPageAccess) | undefined>(NOTES_PAGE_ACCESS_CONTEXT) ?? (() => FULL_NOTES_PAGE_ACCESS);
}
