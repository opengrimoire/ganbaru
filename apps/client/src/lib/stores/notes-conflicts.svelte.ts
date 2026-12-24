import {
  changeNotesBlockText,
  loadNotesPageConflicts,
  NotesConflictError,
  resolveNotesConflict,
  type NotesConflictChoice,
  type NotesFieldConflict,
  type NotesPageConflicts,
} from "$lib/api/notes/conflicts";
import type { NotesBlockTextChoice, NotesSettledBlockConflict } from "$lib/notes/conflicts/block-text-choices";

/**
 * The block text choice helpers, loaded on the first choice: every route imports this store through the Notes store,
 * while only a Notes page with a conflict card makes a choice.
 */
function blockTextChoices(): Promise<typeof import("$lib/notes/conflicts/block-text-choices")> {
  return import("$lib/notes/conflicts/block-text-choices");
}

/** The native choice for a block text card choice: the displayed version is kept as it is. */
function nativeChoice(conflict: NotesFieldConflict, choice: NotesBlockTextChoice): NotesConflictChoice {
  if (choice.kind === "both") return { kind: "both" };
  const displayed = conflict.versions.find((version) => version.version === choice.version)?.displayed ?? false;
  return displayed ? { kind: "displayed" } : { kind: "version", version: choice.version };
}

/**
 * Sync conflicts of the Notes pages the window shows. Views call {@link ensure} from an effect that also reads
 * {@link revision}, so they read again after {@link invalidate}, which marks every loaded read as stale.
 *
 * Block text conflicts this window settles stay as settled entries for the rest of the session, so their choice can
 * be undone and made again after the native conflict closed. The page's history keeps every version a choice set
 * aside beyond that.
 */
function createNotesConflictsStore() {
  let revision = $state(0);
  let reads = $state<Record<string, NotesPageConflicts>>({});
  let settledByPage = $state<Record<string, Record<string, NotesSettledBlockConflict>>>({});
  const loadedRevisions = new Map<string, number>();
  const inFlight = new Map<string, { revision: number; request: Promise<void> }>();

  async function load(pageId: string, requestedRevision: number): Promise<void> {
    try {
      const read = await loadNotesPageConflicts(pageId);
      if (requestedRevision < (loadedRevisions.get(pageId) ?? 0)) return;
      reads = { ...reads, [pageId]: read };
      loadedRevisions.set(pageId, requestedRevision);
    } catch (error: unknown) {
      console.warn("Notes conflicts could not be loaded", error);
    } finally {
      if (inFlight.get(pageId)?.revision === requestedRevision) inFlight.delete(pageId);
    }
  }

  function invalidate(): void {
    revision += 1;
  }

  function settle(pageId: string, blockId: string, entry: NotesSettledBlockConflict | null): void {
    const { [blockId]: _previous, ...rest } = settledByPage[pageId] ?? {};
    settledByPage = { ...settledByPage, [pageId]: entry ? { ...rest, [blockId]: entry } : rest };
  }

  function settledEntry(pageId: string, blockId: string): NotesSettledBlockConflict | undefined {
    return settledByPage[pageId]?.[blockId];
  }

  return {
    /** Bumped by every {@link invalidate}. */
    get revision(): number {
      return revision;
    },
    /** The conflicts last read for a page, or undefined before the first read. */
    read(pageId: string | null | undefined): NotesPageConflicts | undefined {
      return pageId ? reads[pageId] : undefined;
    },
    /** Block text conflicts of a page this window settled, kept or reopened by an undo. */
    settled(pageId: string | null | undefined): NotesSettledBlockConflict[] {
      return pageId ? Object.values(settledByPage[pageId] ?? {}) : [];
    },
    /** Reads a page's conflicts unless they are current or being read. */
    ensure(pageId: string): Promise<void> {
      const current = revision;
      if (loadedRevisions.get(pageId) === current) return Promise.resolve();
      const pending = inFlight.get(pageId);
      if (pending?.revision === current) return pending.request;
      const request = load(pageId, current);
      inFlight.set(pageId, { revision: current, request });
      return request;
    },
    /** Resolves a conflict, then marks every read as stale whether it succeeded or not. */
    async resolve(pageId: string, conflict: NotesFieldConflict, choice: NotesConflictChoice): Promise<void> {
      try {
        await resolveNotesConflict({ pageId, target: conflict.target, id: conflict.id, choice });
      } finally {
        invalidate();
      }
    },
    /**
     * Chooses on a block text card: through the native conflict while it is open, or as a direct change on a card
     * an undo reopened. The outcome is kept so the choice can be undone.
     */
    async chooseBlockText(pageId: string, conflict: NotesFieldConflict, choice: NotesBlockTextChoice): Promise<void> {
      const entry = settledEntry(pageId, conflict.id);
      try {
        const { notesKeptBlockConflict, notesReopenedChoiceChange } = await blockTextChoices();
        if (entry?.phase === "reopened") {
          const change = notesReopenedChoiceChange(pageId, entry.conflict, entry.current, choice);
          if (!change) throw new NotesConflictError("unfit", "the version has no stored text");
          settle(pageId, conflict.id, notesKeptBlockConflict(entry.conflict, choice, await changeNotesBlockText(change)));
          return;
        }
        const outcome = await resolveNotesConflict({
          pageId,
          target: conflict.target,
          id: conflict.id,
          choice: nativeChoice(conflict, choice),
        });
        if (outcome) settle(pageId, conflict.id, notesKeptBlockConflict(conflict, choice, outcome));
      } finally {
        invalidate();
      }
    },
    /** Undoes a kept block text choice and reopens its card. */
    async undoBlockText(pageId: string, blockId: string): Promise<void> {
      const entry = settledEntry(pageId, blockId);
      if (entry?.phase !== "kept") return;
      try {
        const { notesBlockTextUndoChange, notesReopenedBlockConflict } = await blockTextChoices();
        const undone = await changeNotesBlockText(notesBlockTextUndoChange(pageId, entry.outcome));
        settle(pageId, blockId, notesReopenedBlockConflict(entry.conflict, undone));
      } catch (error: unknown) {
        if (error instanceof NotesConflictError && error.code === "resolved") settle(pageId, blockId, null);
        throw error;
      } finally {
        invalidate();
      }
    },
    /**
     * Forgets a settled block text conflict, ending its quick undo; a reopened card keeps the block's current text.
     * Every version a choice set aside stays in the page's history.
     */
    dismissBlockText(pageId: string, blockId: string): void {
      settle(pageId, blockId, null);
    },
    /** Marks every read as stale after a resolution or after sync changed rows. */
    invalidate,
  };
}

export const notesConflicts = createNotesConflictsStore();
