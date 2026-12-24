import { notesErrorDetail } from "$lib/notes/failure";
import { appendNotesBlockChildren, trashNotesBlock, updateNotesBlock } from "$lib/api/notes";
import { isNotesEditConflict, type NotesMutationEffects } from "$lib/api/notes/mutation";
import { mergeNotesBlockText, recordNotesSetAsideEdit } from "$lib/api/notes/conflicts";
import { applyBlockUpdate, blockUpdateFromBlock } from "$lib/notes/blocks/factory";
import { rebaseNotesBlockEdit } from "$lib/notes/editor/block-rebase";
import { NotesHeldEditError } from "./held-edit-notice.svelte";
import {
  CLEAN_BLOCK_SAVE,
  INITIAL_SAVE_QUEUE,
  transitionBlockSave,
  transitionSaveQueue,
  type NotesBlockEditConflict,
  type NotesBlockSaveEvent,
  type NotesBlockSaveState,
  type NotesSaveQueueEvent,
  type NotesSaveQueueState,
  type NotesScheduledBlockSave,
} from "./block-save-state";
import type { NotesBlock, NotesBlockUpdate, NotesBlockWrite } from "$lib/notes/types";

export type { NotesBlockEditConflict };

/**
 * How the user settles a held block edit: keep the editor's content, take the canonical content, or keep the
 * canonical block and insert the editor's content as a new block after it.
 */
export type NotesBlockConflictChoice = "mine" | "theirs" | "both";

export { NotesHeldEditError };

export interface NotesBlockPersistenceContext {
  reconcileCanonicalBlocks?: (blocks: readonly NotesBlock[]) => void;
  readBlock: (blockId: string) => NotesBlock | undefined;
  beforeSave: (blockId: string) => Promise<void>;
  replaceBlock: (block: NotesBlock) => void;
  /** Called with the write queue's failure when it pauses, and with `null` once it runs again. */
  setLoadError: (message: string | null) => void;
  /** Called after each queued write commits, so other windows can refresh the page. */
  onCommitted?: () => void;
  /** Called when a queued write was refused because another window changed its base first. */
  onConflict?: () => void;
  /**
   * Reads one block's canonical content, or `null` when it is trashed or gone. With it, a refused save is replayed
   * on the canonical content instead of being abandoned.
   */
  readCanonicalBlock?: (blockId: string, pageId: string | null) => Promise<NotesBlock | null>;
  /** Whether an input composition is open in the block, whose end writes text from before any merge made meanwhile. */
  isComposing?: (blockId: string) => boolean;
  /** Whether saving the block can change what a database view shows; without it, every save counts. */
  blockSaveChangesDatabases?: (blockId: string) => boolean;
  /** The page the editor shows now; a held edit keeps the page it was made on. */
  currentPageId?: () => string | null;
  /** Called when a block edit is held or its held text changes, and with `null` once the user's choice settles it. */
  onBlockConflict?: (blockId: string, conflict: NotesBlockEditConflict | null) => void;
  /** Called after a settled choice changed which blocks exist, so the page reloads its canonical tree. */
  onCanonicalChanged?: () => void;
  debounceMs: number;
}

export interface NotesBlockPersistence {
  /** A mark of the content the editor holds now, for {@link NotesBlockPersistence.mergedSince}. */
  captureToken: () => number;
  /** Whether a merge changed a block after `token` was taken, so content captured with it may not be written. */
  mergedSince: (blockId: string, token: number) => boolean;
  readCanonicalRevision: (blockId: string) => string | undefined;
  acknowledgeCanonicalBlocks: (blocks: readonly NotesBlock[]) => void;
  retryEditorMutations: () => Promise<void>;
  hasLocalChanges: (blockId: string) => boolean;
  localApplyBlockUpdate: (blockId: string, update: NotesBlockUpdate) => void;
  markBlockLocallyChanged: (blockId: string) => void;
  saveBlockNow: (blockId: string, update: NotesBlockUpdate) => Promise<void>;
  scheduleBlockSave: (blockId: string, update: NotesBlockUpdate) => void;
  flushBlockSave: (blockId: string) => Promise<void>;
  flushPendingBlockSaves: () => Promise<void>;
  discardPendingEditorWrites: () => void;
  enqueueEditorMutation: (mutation: () => Promise<void>) => Promise<void>;
  runBetweenWrites: <T>(read: () => Promise<T>) => Promise<T>;
  /** The held conflict of a block, if its edit waits for the user to choose. */
  readBlockConflict: (blockId: string) => NotesBlockEditConflict | undefined;
  /**
   * Throws {@link NotesHeldEditError} while any block edit waits for the user to choose.
   *
   * @throws NotesHeldEditError when an edit is held.
   */
  assertNoHeldEdits: () => void;
  resolveBlockConflict: (blockId: string, choice: NotesBlockConflictChoice) => Promise<void>;
}

interface ScheduledTimer {
  handle: ReturnType<typeof setTimeout>;
  scheduled: NotesScheduledBlockSave;
}

/** The unsaved blocks a structural edit captured when it was queued, with their edit revision and last queued save. */
type QueuedCapture = Map<string, { revision: number; update: NotesBlockUpdate | undefined }>;

/** Times a refused save is replayed on content that keeps changing before it is held for the user. */
const MAX_REPLAY_ATTEMPTS = 3;

/**
 * Create debounced block persistence helpers for the Notes store. Each block's save lifecycle and the write queue
 * are explicit states moved only by the transitions in `block-save-state.ts`; this module runs their effects
 * (debounce timers, the ordered write chain, and Notes API calls).
 */
export function createNotesBlockPersistence(
  context: NotesBlockPersistenceContext,
): NotesBlockPersistence {
  /** Unsaved blocks by ID; a block without an entry is clean. */
  const blockStates = new Map<string, NotesBlockSaveState>();
  const timers = new Map<string, ScheduledTimer>();
  /** The latest queued save of each block and its text, so a flush without a scheduled save waits for it. */
  const saveChains = new Map<string, { save: Promise<void>; update: NotesBlockUpdate }>();
  /**
   * The edit sequence number of each block's last merge, kept whatever phase the block is in until the page's writes
   * are discarded. Nothing captured before it may be written on a revision that merge produced.
   */
  const mergeCutoffs = new Map<string, number>();
  /** The unsaved blocks each queued structural edit captured, in queue order. */
  const queuedCaptures = new Set<QueuedCapture>();
  const canonicalRevisions = new Map<string, string>();
  const canonicalContentRevisions = new Map<string, string>();
  let editSequence = 0;
  let queue: NotesSaveQueueState = INITIAL_SAVE_QUEUE;
  let mutationChain = Promise.resolve();
  /** Queued writes not yet committed, kept in order so Retry replays them after a failure. */
  const retainedMutations: Array<() => Promise<void>> = [];

  function readState(blockId: string): NotesBlockSaveState {
    return blockStates.get(blockId) ?? CLEAN_BLOCK_SAVE;
  }

  function revisionOf(blockId: string): number {
    const state = readState(blockId);
    return state.phase === "clean" ? 0 : state.revision;
  }

  /** The edit revision of a save queued now. A clean block's text is as new as its last merge, if it had one. */
  function captureRevision(blockId: string): number {
    const state = readState(blockId);
    return state.phase === "clean" ? editSequence : state.revision;
  }

  /** Move one block through its save lifecycle and run the effects the move implies. */
  function dispatch(blockId: string, event: NotesBlockSaveEvent): NotesBlockSaveState {
    const previous = readState(blockId);
    const next = transitionBlockSave(previous, event);
    if (next === previous) return next;
    if (next.phase === "clean") blockStates.delete(blockId);
    else blockStates.set(blockId, next);
    syncTimer(blockId, next);
    const heldBefore = previous.phase === "held" ? previous.conflict : null;
    const heldAfter = next.phase === "held" ? next.conflict : null;
    if (heldBefore !== heldAfter) context.onBlockConflict?.(blockId, heldAfter);
    return next;
  }

  /** Keep exactly one debounce timer per scheduled save, restarting it when a newer save replaces it. */
  function syncTimer(blockId: string, state: NotesBlockSaveState): void {
    const scheduled = state.phase === "dirty" ? state.scheduled : null;
    const timer = timers.get(blockId);
    if (timer?.scheduled === scheduled) return;
    if (timer) clearTimeout(timer.handle);
    timers.delete(blockId);
    if (!scheduled) return;
    const handle = setTimeout(() => {
      timers.delete(blockId);
      void flushScheduledSave(blockId)?.catch(() => undefined);
    }, context.debounceMs);
    timers.set(blockId, { handle, scheduled });
  }

  function dispatchQueue(event: NotesSaveQueueEvent): void {
    const previous = queue;
    queue = transitionSaveQueue(queue, event);
    if (queue !== previous) context.setLoadError(queue.phase === "failed" ? queue.error : null);
  }

  function readCanonicalRevision(blockId: string): string | undefined {
    return context.readBlock(blockId)?.edit_revision ?? canonicalRevisions.get(blockId);
  }

  function readCanonicalContentRevision(blockId: string): string | undefined {
    return context.readBlock(blockId)?.content_revision ?? canonicalContentRevisions.get(blockId);
  }

  function acknowledgeCanonicalBlocks(blocks: readonly NotesBlock[]): void {
    for (const block of blocks) {
      if (block.edit_revision) canonicalRevisions.set(block.id, block.edit_revision);
      if (block.content_revision) canonicalContentRevisions.set(block.id, block.content_revision);
    }
  }

  function markBlockLocallyChanged(blockId: string): void {
    const block = readState(blockId).phase === "clean" ? context.readBlock(blockId) : undefined;
    // Kept for a save that runs after a structural edit took the block out of the tree, so it is still checked.
    if (block?.content_revision) canonicalContentRevisions.set(blockId, block.content_revision);
    dispatch(blockId, { type: "edited", base: block ? blockUpdateFromBlock(block) : null, revision: ++editSequence });
  }

  function hasLocalChanges(blockId: string): boolean {
    return readState(blockId).phase !== "clean";
  }

  function saveEffects(blockId: string): NotesMutationEffects {
    return { changesDatabases: context.blockSaveChangesDatabases?.(blockId) ?? true };
  }

  function localApplyBlockUpdate(blockId: string, update: NotesBlockUpdate): void {
    const block = context.readBlock(blockId);
    if (!block) return;
    markBlockLocallyChanged(blockId);
    context.replaceBlock(applyBlockUpdate(block, update));
  }

  async function saveBlockNow(
    blockId: string,
    queuedUpdate: NotesBlockUpdate,
    queuedRevision = captureRevision(blockId),
  ): Promise<void> {
    const saveGeneration = queue.generation;
    const pageId = context.currentPageId?.() ?? null;
    const save = enqueue(async () => {
      await context.beforeSave(blockId);
      const state = readState(blockId);
      if (saveGeneration !== queue.generation || state.phase === "held") return;
      let sent: NotesScheduledBlockSave = { update: queuedUpdate, revision: queuedRevision };
      if (queuedRevision < (mergeCutoffs.get(blockId) ?? 0)) {
        // A merge superseded this save. Its typing is saved, or waits in the scheduled save that a flush expects sent now.
        if (state.phase !== "dirty" || !state.scheduled) return;
        sent = state.scheduled;
        dispatch(blockId, { type: "flushed" });
        saveChains.set(blockId, { save, update: sent.update });
      }
      const { update, revision } = sent;
      const base = state.phase === "dirty" ? state.base : null;
      let saved: NotesBlock;
      let rebased = false;
      try {
        saved = await updateNotesBlock(blockId, update, readCanonicalContentRevision(blockId), saveEffects(blockId));
      } catch (error) {
        const readCanonicalBlock = context.readCanonicalBlock;
        if (!isNotesEditConflict(error) || !readCanonicalBlock) {
          if (isNotesEditConflict(error)) dispatch(blockId, { type: "abandoned" });
          throw error;
        }
        const replayed = await replayRefusedSave(blockId, pageId, base, update, readCanonicalBlock, saveGeneration);
        if (!replayed) return;
        saved = replayed;
        rebased = true;
      }
      if (saveGeneration !== queue.generation) return;
      acknowledgeCanonicalBlocks([saved]);
      if (rebased) markMerged(blockId);
      context.reconcileCanonicalBlocks?.([saved]);
      if (rebased && isCaptured(blockId)) {
        holdConflict({ blockId, pageId, kind: "text", mine: update, theirs: saved });
        refreshRevisions(blockId, saved);
        return;
      }
      const current = readState(blockId);
      const latest = current.phase === "clean" || (current.phase === "dirty" && current.revision === revision);
      dispatch(blockId, { type: "saved", revision, saved: blockUpdateFromBlock(saved) });
      if (latest) {
        if (context.readBlock(blockId)) context.replaceBlock(saved);
        return;
      }
      refreshRevisions(blockId, saved);
      if (rebased) await replayLaterTyping(blockId, pageId, update, saved, saveGeneration);
    });
    saveChains.set(blockId, { save, update: queuedUpdate });
    try {
      await save;
    } finally {
      if (saveChains.get(blockId)?.save === save) saveChains.delete(blockId);
    }
  }

  /** Give the local block the revisions of its saved content, keeping the local text. */
  function refreshRevisions(blockId: string, saved: NotesBlock): void {
    const block = context.readBlock(blockId);
    if (!block) return;
    const revisions = { edit_revision: saved.edit_revision, content_revision: saved.content_revision };
    context.replaceBlock({ ...block, ...revisions });
  }

  /**
   * Merges block text both sides changed. A failed merge counts as an abstained one, so the edit is held for the
   * user and nothing is lost.
   */
  async function mergeText(
    base: Record<string, unknown>,
    local: Record<string, unknown>,
    canonical: Record<string, unknown>,
  ): Promise<Record<string, unknown> | null> {
    try {
      return await mergeNotesBlockText(base, local, canonical);
    } catch (error) {
      console.warn("Notes block text merge failed:", error);
      return null;
    }
  }

  /**
   * Replays a save refused because the block's canonical content changed meanwhile, again from the new content when
   * it changes during the replay. Returns the saved block, or `null` when the edit is held for the user because the
   * texts do not merge, the block was removed, or its content kept changing, or when the page's writes were discarded.
   */
  async function replayRefusedSave(
    blockId: string,
    pageId: string | null,
    base: NotesBlockUpdate | null,
    update: NotesBlockUpdate,
    readCanonicalBlock: (blockId: string, pageId: string | null) => Promise<NotesBlock | null>,
    saveGeneration: number,
  ): Promise<NotesBlock | null> {
    for (let attempt = 1; ; attempt += 1) {
      const canonical = await readCanonicalBlock(blockId, pageId);
      const result = await rebaseNotesBlockEdit(
        base ?? undefined,
        update,
        canonical ? blockUpdateFromBlock(canonical) : null,
        mergeText,
      );
      if (saveGeneration !== queue.generation) return null;
      if (canonical && result.kind === "rebased" && !isCaptured(blockId)) {
        try {
          return await updateNotesBlock(blockId, result.update, canonical.content_revision, saveEffects(blockId));
        } catch (error) {
          if (!isNotesEditConflict(error)) throw error;
          if (saveGeneration !== queue.generation) return null;
          if (attempt < MAX_REPLAY_ATTEMPTS) continue;
        }
      }
      holdConflict({ blockId, pageId, kind: canonical ? "text" : "removed", mine: update, theirs: canonical });
      return null;
    }
  }

  /**
   * Holds a block edit for the user to choose, keeping typing scheduled after the refused save as the held text, or
   * else the typing a queued structural edit captured.
   */
  function holdConflict(conflict: NotesBlockEditConflict): void {
    const state = readState(conflict.blockId);
    const scheduled = state.phase === "dirty" ? state.scheduled?.update : undefined;
    const mine = scheduled ?? capturedUpdate(conflict.blockId) ?? conflict.mine;
    dispatch(conflict.blockId, { type: "held", conflict: { ...conflict, mine } });
  }

  /** Holds the typing of a block missing from the tree, unless the block has no save waiting. */
  function holdLaterTyping(conflict: NotesBlockEditConflict): void {
    const { blockId } = conflict;
    const state = readState(blockId);
    if (state.phase !== "dirty") return;
    const mine = state.scheduled?.update ?? saveChains.get(blockId)?.update ?? conflict.mine;
    if (mine === conflict.mine && !isCaptured(blockId)) {
      dispatch(blockId, { type: "abandoned" });
      return;
    }
    dispatch(blockId, { type: "held", conflict: { ...conflict, mine: capturedUpdate(blockId) ?? mine } });
  }

  /** The typing of a block that the earliest queued structural edit captured. */
  function capturedUpdate(blockId: string): NotesBlockUpdate | undefined {
    for (const captured of queuedCaptures) {
      const update = captured.get(blockId)?.update;
      if (update) return update;
    }
    return undefined;
  }

  /** Whether a queued structural edit or an input composition holds the block's text from before a merge. */
  function isCaptured(blockId: string): boolean {
    if (context.isComposing?.(blockId)) return true;
    return [...queuedCaptures].some((captured) => captured.has(blockId));
  }

  /** Record that a merge produced the block's canonical revision, so nothing captured earlier may be written on it. */
  function markMerged(blockId: string): void {
    mergeCutoffs.set(blockId, ++editSequence);
  }

  function captureToken(): number {
    return editSequence;
  }

  function mergedSince(blockId: string, token: number): boolean {
    const cutoff = mergeCutoffs.get(blockId);
    return cutoff !== undefined && (token < cutoff || readState(blockId).phase === "held");
  }

  /**
   * Carries typing made while a replayed save was in flight onto the merged content it saved, so the next save keeps
   * the canonical changes the replay took. Typing that clashes with what the replay took is held for the user, and
   * typing made during the merge is merged again from the newest content.
   */
  async function replayLaterTyping(
    blockId: string,
    pageId: string | null,
    sent: NotesBlockUpdate,
    saved: NotesBlock,
    saveGeneration: number,
  ): Promise<void> {
    for (;;) {
      const current = context.readBlock(blockId);
      if (!current) {
        // The block left the tree meanwhile, so its later typing has no text to merge with.
        markMerged(blockId);
        holdLaterTyping({ blockId, pageId, kind: "text", mine: sent, theirs: saved });
        return;
      }
      const revision = revisionOf(blockId);
      const later = blockUpdateFromBlock(current);
      const result = await rebaseNotesBlockEdit(sent, later, blockUpdateFromBlock(saved), mergeText);
      if (saveGeneration !== queue.generation || readState(blockId).phase !== "dirty") return;
      if (isCaptured(blockId)) {
        markMerged(blockId);
        holdConflict({ blockId, pageId, kind: "text", mine: sent, theirs: saved });
        return;
      }
      if (revisionOf(blockId) !== revision) continue;
      if (result.kind !== "rebased") {
        holdConflict({ blockId, pageId, kind: "text", mine: later, theirs: saved });
        return;
      }
      markMerged(blockId);
      dispatch(blockId, { type: "replayed", update: result.update, revision: ++editSequence });
      const latest = context.readBlock(blockId);
      if (!latest) return;
      const revisions = { edit_revision: saved.edit_revision, content_revision: saved.content_revision };
      context.replaceBlock(applyBlockUpdate({ ...latest, ...revisions }, result.update));
      return;
    }
  }

  function readBlockConflict(blockId: string): NotesBlockEditConflict | undefined {
    const state = readState(blockId);
    return state.phase === "held" ? state.conflict : undefined;
  }

  function assertNoHeldEdits(): void {
    const blockIds: string[] = [];
    const pageIds = new Set<string>();
    for (const [blockId, state] of blockStates) {
      if (state.phase !== "held") continue;
      blockIds.push(blockId);
      if (state.conflict.pageId) pageIds.add(state.conflict.pageId);
    }
    if (blockIds.length > 0) throw new NotesHeldEditError(blockIds, [...pageIds]);
  }

  /**
   * Saves the user's choice for a held block edit after the queued writes, on the block's current canonical content. The
   * text the choice replaces or discards is recorded in the page's history first.
   */
  function resolveBlockConflict(blockId: string, choice: NotesBlockConflictChoice): Promise<void> {
    if (!readBlockConflict(blockId)) return Promise.resolve();
    return runChoice(async () => {
      const held = readBlockConflict(blockId);
      if (!held) return;
      const local = context.readBlock(blockId);
      const mine = local ? blockUpdateFromBlock(local) : held.mine;
      const canonical = context.readCanonicalBlock
        ? await context.readCanonicalBlock(blockId, held.pageId)
        : held.theirs;
      // The text a choice sets aside goes to the page's history first, so the choice stays reversible from there.
      if (held.pageId && choice === "theirs") await recordNotesSetAsideEdit(held.pageId, blockId, mine);
      if (held.pageId && choice === "mine" && canonical) {
        await recordNotesSetAsideEdit(held.pageId, blockId, blockUpdateFromBlock(canonical));
      }
      if (choice === "theirs") {
        dispatch(blockId, { type: "settled" });
        if (canonical) {
          acknowledgeCanonicalBlocks([canonical]);
          context.replaceBlock(canonical);
        }
        context.onCanonicalChanged?.();
        return;
      }
      if (choice === "both" && canonical) {
        const write = { ...mine, id: crypto.randomUUID() } as NotesBlockWrite;
        await appendNotesBlockChildren({ parent: canonical.parent, after: blockId, children: [write] });
        dispatch(blockId, { type: "settled" });
        acknowledgeCanonicalBlocks([canonical]);
        context.replaceBlock(canonical);
        context.onCanonicalChanged?.();
        return;
      }
      const revision = canonical ? canonical.content_revision : (await trashNotesBlock(blockId, false)).content_revision;
      const saved = await updateNotesBlock(blockId, mine, revision, saveEffects(blockId));
      dispatch(blockId, { type: "settled" });
      acknowledgeCanonicalBlocks([saved]);
      context.reconcileCanonicalBlocks?.([saved]);
      if (local) context.replaceBlock(saved);
      if (!canonical || !local) context.onCanonicalChanged?.();
    });
  }

  function scheduleBlockSave(blockId: string, update: NotesBlockUpdate): void {
    dispatch(blockId, { type: "scheduled", update, revision: captureRevision(blockId) });
  }

  /** Sends a block's scheduled save to the write queue, or returns `null` when none is scheduled. */
  function flushScheduledSave(blockId: string): Promise<void> | null {
    const state = readState(blockId);
    if (state.phase !== "dirty" || !state.scheduled) return null;
    const { update, revision } = state.scheduled;
    dispatch(blockId, { type: "flushed" });
    return saveBlockNow(blockId, update, revision);
  }

  async function flushBlockSave(blockId: string): Promise<void> {
    const flushed = flushScheduledSave(blockId);
    if (flushed) return flushed;
    await saveChains.get(blockId)?.save;
  }

  /** Serializes content, structural edits, and history writes in input order. */
  function enqueue(mutation: () => Promise<void>): Promise<void> {
    retainedMutations.push(mutation);
    return runQueued(mutation);
  }

  function runQueued(mutation: () => Promise<void>): Promise<void> {
    const operationGeneration = queue.generation;
    const operation = mutationChain.then(async () => {
      if (operationGeneration !== queue.generation) return;
      let conflicted = false;
      try {
        await mutation();
      } catch (error) {
        // A refused base cannot succeed on retry, so the page reloads instead of holding the queue.
        if (!isNotesEditConflict(error)) throw error;
        conflicted = true;
      }
      if (operationGeneration !== queue.generation) return;
      const index = retainedMutations.indexOf(mutation);
      if (index >= 0) retainedMutations.splice(index, 1);
      if (conflicted) context.onConflict?.();
      else context.onCommitted?.();
    });
    mutationChain = operation;
    void operation.catch((error: unknown) => {
      dispatchQueue({ type: "write-failed", generation: operationGeneration, error: notesErrorDetail(error) });
    });
    return operation;
  }

  /**
   * Run a held-edit choice after the writes queued so far. The conflict card reports its failure and keeps the
   * edit held, so a failed choice is neither retained for Retry nor allowed to pause later writes.
   */
  function runChoice(choice: () => Promise<void>): Promise<void> {
    const operationGeneration = queue.generation;
    const previous = mutationChain;
    const result = previous.then(async () => {
      if (operationGeneration !== queue.generation) return;
      try {
        await choice();
      } catch (error) {
        if (!isNotesEditConflict(error)) throw error;
        if (operationGeneration === queue.generation) context.onConflict?.();
        return;
      }
      if (operationGeneration === queue.generation) context.onCommitted?.();
    });
    mutationChain = result.then(() => undefined, () => previous);
    return result;
  }

  /**
   * Run a canonical read after the writes queued so far and before later ones, without retaining it for retry or
   * reporting it as a commit. A failed read leaves the queue as it was.
   */
  function runBetweenWrites<T>(read: () => Promise<T>): Promise<T> {
    const previous = mutationChain;
    const result = previous.then(read);
    mutationChain = result.then(() => undefined, () => previous);
    return result;
  }

  /** Retries retained writes in order without replacing the user's local draft. */
  function retryEditorMutations(): Promise<void> {
    if (queue.phase !== "failed") return flushPendingBlockSaves();
    dispatchQueue({ type: "retried" });
    mutationChain = Promise.resolve();
    for (const mutation of [...retainedMutations]) void runQueued(mutation).catch(() => undefined);
    return flushPendingBlockSaves();
  }

  function flushPendingBlockSaves(): Promise<void> {
    for (const blockId of [...blockStates.keys()]) {
      void flushScheduledSave(blockId)?.catch(() => undefined);
    }
    return mutationChain;
  }

  /** Abandon local writes only after their selected page is confirmed inactive. */
  function discardPendingEditorWrites(): void {
    for (const timer of timers.values()) clearTimeout(timer.handle);
    timers.clear();
    retainedMutations.length = 0;
    const heldBlockIds = [...blockStates].filter(([, state]) => state.phase === "held").map(([blockId]) => blockId);
    blockStates.clear();
    for (const blockId of heldBlockIds) context.onBlockConflict?.(blockId, null);
    canonicalRevisions.clear();
    canonicalContentRevisions.clear();
    saveChains.clear();
    mergeCutoffs.clear();
    queuedCaptures.clear();
    mutationChain = Promise.resolve();
    dispatchQueue({ type: "discarded" });
  }

  /** Captures pending typing before a structural edit enters the same write queue. */
  function enqueueEditorMutation(mutation: () => Promise<void>): Promise<void> {
    void flushPendingBlockSaves().catch(() => undefined);
    const captured: QueuedCapture = new Map();
    for (const [blockId, state] of blockStates) {
      if (state.phase !== "dirty") continue;
      captured.set(blockId, { revision: state.revision, update: saveChains.get(blockId)?.update });
    }
    queuedCaptures.add(captured);
    const generation = queue.generation;
    return enqueue(async () => {
      try {
        await mutation();
      } catch (error) {
        if (isNotesEditConflict(error)) {
          queuedCaptures.delete(captured);
          if (generation === queue.generation) undoRefusedCapture(captured);
        }
        throw error;
      }
      queuedCaptures.delete(captured);
      for (const [blockId, { revision }] of captured) dispatch(blockId, { type: "committed", revision });
    });
  }

  /**
   * Drops the local effects of a refused structural edit. Its dirty blocks are abandoned to the canonical reload. A
   * block whose typing was held gets that typing back, because the local block shows what the refused edit made of it.
   */
  function undoRefusedCapture(captured: QueuedCapture): void {
    for (const [blockId, { revision, update }] of captured) {
      const state = dispatch(blockId, { type: "abandoned" });
      if (state.phase !== "held" || !update) continue;
      const local = context.readBlock(blockId);
      if (local && state.revision > revision && state.conflict.pageId) {
        // Typing made on the result of the refused edit has no block to return to, so the page's history keeps it.
        recordNotesSetAsideEdit(state.conflict.pageId, blockId, blockUpdateFromBlock(local)).catch((error: unknown) => {
          console.warn("Recording typing of a refused Notes edit failed:", error);
        });
      }
      for (const other of queuedCaptures) other.delete(blockId);
      dispatch(blockId, { type: "scheduled", update, revision: state.revision });
      if (local) context.replaceBlock(applyBlockUpdate(local, update));
    }
  }

  return {
    captureToken,
    mergedSince,
    readCanonicalRevision,
    acknowledgeCanonicalBlocks,
    retryEditorMutations,
    enqueueEditorMutation,
    runBetweenWrites,
    readBlockConflict,
    assertNoHeldEdits,
    resolveBlockConflict,
    hasLocalChanges,
    localApplyBlockUpdate,
    markBlockLocallyChanged,
    saveBlockNow,
    scheduleBlockSave,
    flushBlockSave,
    flushPendingBlockSaves,
    discardPendingEditorWrites,
  };
}
