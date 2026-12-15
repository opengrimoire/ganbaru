import type { NotesBlock, NotesPage } from "$lib/notes/types";

/**
 * Whether saving a block's content can change what a database view shows. A view shows its rows' properties, and a
 * row's last edited time moves with its body, so edits in a row page count. A child page or child database block
 * carries a title that views show. Text in any other page changes no view, so typing there leaves views loaded.
 * Without the block or its page, the save counts as a change.
 */
export function notesBlockSaveChangesDatabases(
  block: NotesBlock | undefined,
  page: NotesPage | null,
): boolean {
  if (!block || !page) return true;
  if (block.type === "child_page" || block.type === "child_database") return true;
  return page.parent.type === "data_source_id";
}
