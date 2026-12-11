import { getNotesPageSharedRoots } from "$lib/api/notes";
import { translate } from "$lib/i18n/translator.svelte";
import { notesFailure } from "$lib/notes/failure";
import type { NotesPageRootsRead } from "$lib/notes/pages/page-access";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/**
 * The shared roots of each Notes page, read when a pane selects the page so they usually land with the page itself,
 * and kept across editor mounts so reopening a page shows its title actions at once while they are read again.
 * Editors showing a page retain it; a change to the shared roots list drops every page no editor shows, since a page
 * may have moved into or out of a shared space.
 */

/** The most pages whose roots are kept for no editor, the oldest dropped first. */
const MAX_UNSHOWN_READS = 64;

const reads = $state<Record<string, NotesPageRootsRead>>({});
/** How many mounted editors show each page. */
const shown = new Map<string, number>();
let nextToken = 0;

onActiveVaultIdentityChange(() => {
  // Moving the token forward drops every read still running for the previous vault.
  nextToken += 1;
  for (const pageId of Object.keys(reads)) delete reads[pageId];
});

/** Drops the oldest reads no editor shows until at most `MAX_UNSHOWN_READS` of them remain. */
function trimUnshown(): void {
  const unshown = Object.keys(reads).filter((pageId) => !shown.has(pageId));
  for (const pageId of unshown.slice(0, Math.max(0, unshown.length - MAX_UNSHOWN_READS))) delete reads[pageId];
}

async function load(pageId: string): Promise<void> {
  const token = ++nextToken;
  const current = reads[pageId];
  const previous = current?.phase === "ready" ? current.roots : current?.phase === "loading" ? current.previous : null;
  // A reread moves the page to the end, so trimming drops the pages read longest ago.
  delete reads[pageId];
  const answered = current !== undefined && (current.phase !== "loading" || current.answered);
  reads[pageId] = { phase: "loading", token, previous, answered };
  trimUnshown();
  try {
    const roots = await getNotesPageSharedRoots(pageId);
    const latest = reads[pageId];
    if (latest?.phase !== "loading" || latest.token !== token) return;
    reads[pageId] = { phase: "ready", roots };
  } catch (error: unknown) {
    const latest = reads[pageId];
    if (latest?.phase !== "loading" || latest.token !== token) return;
    reads[pageId] = { phase: "failed", failure: notesFailure(error, translate("notes.pageAccessReadFailed")) };
  }
}

/** Notes page roots state: the read per page and the actions that start it and keep it for the editors showing it. */
export function getNotesPageRoots() {
  return {
    read(pageId: string): NotesPageRootsRead | null {
      return reads[pageId] ?? null;
    },
    /** Reads `pageId`'s roots again, keeping the last ones meanwhile. */
    refresh(pageId: string): void {
      void load(pageId);
    },
    /** Reads `pageId`'s roots unless a read is already running, so a read started on selection is not repeated. */
    ensure(pageId: string): void {
      if (reads[pageId]?.phase !== "loading") void load(pageId);
    },
    /** Marks `pageId` as shown by an editor until the returned release runs. */
    retain(pageId: string): () => void {
      shown.set(pageId, (shown.get(pageId) ?? 0) + 1);
      return () => {
        const count = (shown.get(pageId) ?? 1) - 1;
        if (count > 0) shown.set(pageId, count);
        else shown.delete(pageId);
      };
    },
    /** Drops the roots of every page no editor shows, after the shared roots list changed. */
    dropUnshown(): void {
      for (const pageId of Object.keys(reads)) if (!shown.has(pageId)) delete reads[pageId];
    },
  };
}
