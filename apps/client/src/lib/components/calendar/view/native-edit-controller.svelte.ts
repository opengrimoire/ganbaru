import {
  CalendarCommitFailure, commitCalendarEdit, previewCalendarEdit,
  type CalendarCommitReceipt, type CalendarCommitRequest, type CalendarEditIntent, type CalendarMutationIntent,
  type CalendarEditPreview, type CalendarPreviewRequest,
} from "$lib/api/calendar-edit";
import { activeVaultIdentity } from "$lib/vault/active-vault";
import {
  IDLE_NATIVE_COMMIT, commitRunning, commitUncertain, retainedCommit, transitionNativeCommit,
  type NativeCommitEvent, type NativeCommitState,
} from "./native-commit-state";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";

export interface CalendarEditContext {
  vaultId: string;
  vaultGeneration: number;
}

export interface CalendarEditDraft extends CalendarEditContext {
  sessionKey: number;
  edit: CalendarMutationIntent;
  window: CalendarPreviewRequest["window"];
}

/** Coalesces previews of drafts that change while the user types or drags. */
const PREVIEW_DELAY_MS = 200;
/**
 * Waits before reading a failed preview again. Previews are read-only, and their failures are usually brief native
 * contention after another Save, so they retry silently before the panel reports an error.
 */
const PREVIEW_RETRY_DELAYS_MS = [250, 750, 1500] as const;

interface PendingPreview {
  input: CalendarEditDraft;
  key: string;
  generation: number;
  commandId: string;
}

interface PendingCommit {
  intentKey: string;
  request: CalendarCommitRequest;
  preview: CalendarEditPreview;
}

/** A write whose reply arrived; a deletion or Undo also waits for its projections to refresh. */
interface AcceptedCommit extends PendingCommit {
  receipt: CalendarCommitReceipt;
  receivedAt: number;
  awaitsRefresh: boolean;
}

function intentKey(input: CalendarEditDraft): string {
  // View navigation does not alter an already reviewed durable intent.
  return JSON.stringify([input.vaultId, input.sessionKey, input.edit]);
}

/** Coalesce native reviews and retain immutable commit requests after uncertain replies. */
export class NativeCalendarEditController {
  preview = $state.raw<CalendarEditPreview | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  private commitState = $state.raw<NativeCommitState<PendingCommit>>(IDLE_NATIVE_COMMIT);
  private accepted = $state.raw<AcceptedCommit | null>(null);
  private generation = 0;
  private commandId: string;
  private desired: PendingPreview | null = null;
  private running: Promise<void> | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private wakeRetry: (() => void) | null = null;
  private failedGeneration: number | null = null;
  private lastError: unknown;

  constructor(
    private readonly context: () => CalendarEditContext | null,
    private readonly loadPreview = previewCalendarEdit,
    private readonly writeCommit = commitCalendarEdit,
    private readonly newCommandId: () => string = () => crypto.randomUUID(),
    private readonly vaultIdentity: () => string | null = () => this.context()?.vaultId ?? null,
    private readonly previewDelayMs: number = PREVIEW_DELAY_MS,
  ) {
    this.commandId = this.newCommandId();
  }

  /** Whether a Save, deletion, or Undo is writing or reading the review it writes from. */
  get committing(): boolean {
    return commitRunning(this.commitState);
  }

  /** Whether the reply to the retained request was lost, including while it is retried. */
  get uncertain(): boolean {
    return commitUncertain(this.commitState);
  }

  /** Whether an accepted deletion or Undo still waits for its projections to refresh. */
  get resultPending(): boolean {
    return this.accepted?.awaitsRefresh ?? false;
  }

  private get pendingCommit(): PendingCommit | null {
    return retainedCommit(this.commitState);
  }

  /** Replace pending work, with at most one IPC preview and one latest draft retained. */
  update(input: CalendarEditDraft | null): void {
    if (!input) {
      this.reset();
      return;
    }
    const key = JSON.stringify(input);
    if (this.resultPending && this.accepted?.intentKey !== intentKey(input)) {
      throw new CalendarCommitFailure("unknown", "Refresh the accepted Calendar operation before starting another deletion");
    }
    if (key === this.desired?.key) return;
    if (this.desired && (this.desired.input.sessionKey !== input.sessionKey
      || this.desired.input.vaultId !== input.vaultId)) this.commandId = this.newCommandId();
    if ("kind" in input.edit && this.pendingCommit && this.pendingCommit.intentKey !== intentKey(input)
      && this.desired && intentKey(this.desired.input) !== intentKey(input)) {
      // A changed creation draft cannot borrow the identity of an uncertain write.
      this.commandId = this.newCommandId();
    }
    if (this.accepted && this.accepted.intentKey !== intentKey(input)) {
      this.accepted = null;
      this.commandId = this.newCommandId();
    }
    this.desired = { input: structuredClone($state.snapshot(input)), key,
      generation: ++this.generation, commandId: this.commandId };
    this.preview = null;
    this.error = null;
    this.failedGeneration = null;
    this.loading = true;
    this.wakeRetry?.();
    this.schedule();
  }

  private isCurrentContext(input: CalendarEditContext): boolean {
    const context = this.context();
    return context?.vaultId === input.vaultId && context.vaultGeneration === input.vaultGeneration
      && this.vaultIdentity() === input.vaultId;
  }

  /** Availability belongs to the current native process generation. */
  acceptsContext(input: CalendarEditContext): boolean {
    return this.isCurrentContext(input);
  }

  /** Read contours only for the exact current draft, including before the next effect flush. */
  previewFor(input: CalendarEditDraft): CalendarEditPreview | null {
    const preview = this.preview;
    return preview && this.desired?.key === JSON.stringify(input) && this.isCurrentContext(input) ? preview : null;
  }

  private clearTimer(): void {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.timer = undefined;
  }

  private schedule(): void {
    this.clearTimer();
    if (this.running || !this.desired) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.start();
    }, this.previewDelayMs);
  }

  private start(): Promise<void> {
    if (this.running) return this.running;
    const work = this.desired;
    if (!work) return Promise.resolve();
    this.clearTimer();
    this.running = this.read(work).finally(() => {
      this.running = null;
      if (this.desired && this.desired.generation !== work.generation) this.schedule();
    });
    return this.running;
  }

  private isCurrentWork(work: PendingPreview): boolean {
    return this.desired?.generation === work.generation && this.isCurrentContext(work.input);
  }

  /** Retry a failed read while its draft is still current; a newer draft or reset ends the wait early. */
  private async loadWithRetry(work: PendingPreview): Promise<CalendarEditPreview> {
    for (let attempt = 0; ; attempt += 1) {
      try {
        return await this.loadPreview({ commandId: work.commandId, edit: work.input.edit, window: work.input.window });
      } catch (error) {
        const delay = PREVIEW_RETRY_DELAYS_MS[attempt];
        if (delay === undefined || !this.isCurrentWork(work)) throw error;
        await new Promise<void>((resolve) => {
          const timer = setTimeout(resolve, delay);
          this.wakeRetry = () => { clearTimeout(timer); resolve(); };
        });
        this.wakeRetry = null;
        if (!this.isCurrentWork(work)) throw error;
      }
    }
  }

  private async read(work: PendingPreview): Promise<void> {
    try {
      const preview = await this.loadWithRetry(work);
      if (!this.isCurrentWork(work)) return;
      if (preview.vaultId !== work.input.vaultId || preview.vaultGeneration !== work.input.vaultGeneration) {
        throw new Error("Calendar review belongs to a previous vault context");
      }
      this.preview = preview;
    } catch (error) {
      if (!this.isCurrentWork(work)) return;
      this.lastError = error;
      this.failedGeneration = work.generation;
      this.error = error instanceof Error ? error.message : String(error);
    } finally {
      if (this.desired?.generation === work.generation) this.loading = false;
    }
  }

  /** Wait for this exact draft, never for a newer editor generation. */
  async review(input: CalendarEditDraft): Promise<CalendarEditPreview> {
    this.update(input);
    const work = this.desired;
    if (!work) throw new Error("Calendar editor closed before review");
    this.clearTimer();
    this.failedGeneration = null;
    this.error = null;
    while (this.desired?.generation === work.generation && this.isCurrentContext(input)) {
      if (this.preview) return this.preview;
      await this.start();
      if (this.failedGeneration === work.generation) throw this.lastError;
    }
    throw new Error("Calendar editor or vault changed during review");
  }

  /** Refresh native protection immediately before opening a deletion confirmation. */
  async reviewDeletion(input: CalendarEditDraft): Promise<CalendarEditPreview> {
    if (this.pendingCommit || this.resultPending || this.committing) throw new Error("Resolve the previous Calendar operation first");
    this.desired = null;
    this.preview = null;
    return this.review(input);
  }

  /** Reuse confirmed results if only the subsequent cache refresh failed. */
  async commit(input: CalendarEditDraft): Promise<CalendarCommitReceipt> {
    if (this.committing) throw new Error("Calendar Save is already in progress");
    const key = intentKey(input);
    if (this.accepted?.intentKey === key && this.isCurrentContext(input)) return this.accepted.receipt;
    if (this.pendingCommit && (this.pendingCommit.intentKey !== key
      || this.pendingCommit.request.vaultId !== this.vaultIdentity())) {
      throw new CalendarCommitFailure("unknown", "The previous Save is unresolved; retry its original draft first");
    }
    const retained = this.pendingCommit;
    if (!retained) this.dispatchCommit({ type: "reviewStarted" });
    try {
      if (retained) return await this.send(retained);
      const preview = await this.review(input);
      return await this.send({ intentKey: key, preview, request: {
        vaultId: preview.vaultId, vaultGeneration: preview.vaultGeneration,
        commandId: preview.commandId, reviewRevision: preview.reviewRevision,
        edit: structuredClone($state.snapshot(input.edit)),
      } });
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
      throw error;
    } finally {
      this.dispatchCommit({ type: "reviewEnded" });
    }
  }

  /** Keep the retained semantic action when checking whether a retry may close the panel. */
  get pendingAction(): CalendarEditIntent["action"] {
    const intent = this.pendingCommit?.request.edit;
    return intent && "action" in intent ? intent.action : undefined;
  }

  /** Keep the exact reviewed selection through an explicit stop confirmation. */
  async commitReviewed(input: CalendarEditDraft, preview: CalendarEditPreview, stopActive: boolean): Promise<CalendarCommitReceipt> {
    if (this.committing) throw new Error("Calendar operation is already in progress");
    if (this.pendingCommit || this.resultPending) throw new CalendarCommitFailure("unknown", "Resolve the previous Calendar operation first");
    if (!("kind" in input.edit) || input.edit.kind !== "delete" || !preview.deletion
      || this.previewFor(input) !== preview || !this.isCurrentContext(input)) {
      throw new Error("Calendar deletion selection changed during confirmation");
    }
    return this.send({ intentKey: intentKey(input), preview, request: {
      vaultId: preview.vaultId, vaultGeneration: preview.vaultGeneration,
      commandId: preview.commandId, reviewRevision: preview.reviewRevision,
      edit: { ...structuredClone($state.snapshot(input.edit)), stopActive },
    } });
  }

  /** Submit only the accepted deletion identity and native preimage revision. */
  async undoDeletion(preview: CalendarEditPreview, receipt: CalendarCommitReceipt): Promise<CalendarCommitReceipt> {
    if (this.committing || this.pendingCommit || this.resultPending) throw new Error("Resolve the current Calendar operation before Undo");
    if (!receipt.undoReviewRevision || !this.isCurrentContext(preview)) throw new Error("Calendar Undo belongs to an unavailable vault context");
    const request: CalendarCommitRequest = { vaultId: preview.vaultId, vaultGeneration: preview.vaultGeneration,
      commandId: this.newCommandId(), reviewRevision: receipt.undoReviewRevision,
      edit: { kind: "undo_delete", deleteCommandId: receipt.commandId } };
    return this.send({ intentKey: JSON.stringify(["undo_delete", request.vaultId, receipt.commandId]), request, preview });
  }

  get pendingKind(): "edit" | "create" | "schedule_tasks" | "delete" | "undo_delete" | undefined {
    const intent = this.pendingCommit?.request.edit ?? (this.resultPending ? this.accepted?.request.edit : undefined);
    return intent ? "kind" in intent ? intent.kind : "edit" : undefined;
  }

  get retainedPreview(): CalendarEditPreview | null {
    return this.pendingCommit?.preview ?? (this.resultPending ? this.accepted?.preview ?? null : null);
  }

  get acceptedResultAgeMs(): number {
    return this.accepted ? Math.max(0, performance.now() - this.accepted.receivedAt) : 0;
  }

  /** Acknowledge only after all affected projections have refreshed successfully. */
  acknowledgeResult(commandId: string): void {
    if (this.accepted?.receipt.commandId === commandId) {
      this.accepted = null;
      this.commandId = this.newCommandId();
    }
  }

  /** Closing after retry is safe only when the selected editor still has the saved intent. */
  matchesPending(input: CalendarEditDraft): boolean {
    return this.pendingCommit?.intentKey === intentKey(input);
  }

  /** Resolve the retained request even if its original panel has been closed. */
  async retryPending(): Promise<CalendarCommitReceipt> {
    if (this.committing) throw new Error("Calendar Save is already in progress");
    if (this.resultPending && this.accepted?.request.vaultId === this.vaultIdentity()) return this.accepted.receipt;
    const retained = this.pendingCommit;
    if (!retained || retained.request.vaultId !== this.vaultIdentity()) {
      throw new Error("Return to the original Calendar vault before retrying Save");
    }
    return this.send(retained);
  }

  private dispatchCommit(event: NativeCommitEvent<PendingCommit>): void {
    this.commitState = transitionNativeCommit(this.commitState, event);
  }

  /** Write `pending`, a new request or the uncertain one retained, and keep it until its reply is known. */
  private async send(pending: PendingCommit): Promise<CalendarCommitReceipt> {
    this.dispatchCommit({ type: "sendStarted", pending });
    if (this.commitState.phase !== "sending" || this.commitState.pending !== pending) {
      throw new Error("Calendar operation is already in progress");
    }
    try {
      const receipt = await this.writeCommit(pending.request);
      const edit = pending.request.edit;
      const awaitsRefresh = "kind" in edit && (edit.kind === "delete" || edit.kind === "undo_delete");
      this.accepted = { ...pending, receipt, receivedAt: performance.now(), awaitsRefresh };
      this.dispatchCommit({ type: "sendResolved" });
      this.error = null;
      return receipt;
    } catch (error) {
      if (error instanceof CalendarCommitFailure && error.outcome === "rejected") {
        this.dispatchCommit({ type: "sendResolved" });
        this.commandId = this.newCommandId();
        this.desired = null;
        this.preview = null;
      } else {
        this.dispatchCommit({ type: "sendLost" });
      }
      this.error = error instanceof Error ? error.message : String(error);
      throw error;
    }
  }

  /** Cancel presentation work. Accepted writes and uncertain receipts remain recoverable. */
  reset(): void {
    this.clearTimer();
    this.generation += 1;
    this.desired = null;
    this.wakeRetry?.();
    this.commandId = this.newCommandId();
    this.preview = null;
    this.loading = false;
    this.error = null;
    if (!this.resultPending) this.accepted = null;
  }
}

type NativeCalendarEditKind = "panel" | "direct" | "delete";

const controllers = new Map<`${WorkspacePaneScope}:${NativeCalendarEditKind}`, NativeCalendarEditController>();

/**
 * Keep one controller per split pane scope and kind (panel, direct drag, deletion) so uncertain Saves survive
 * Calendar view remounts.
 */
export function getNativeCalendarEditController(
  context: () => CalendarEditContext | null,
  kind: NativeCalendarEditKind = "panel",
  scope: WorkspacePaneScope = "primary",
): NativeCalendarEditController {
  const key = `${scope}:${kind}` as const;
  let controller = controllers.get(key);
  if (!controller) {
    // A deletion draft only changes with the selection or scope, so its review starts at once and the panel
    // names archive or delete without a visible wait.
    controller = new NativeCalendarEditController(context, undefined, undefined, undefined, activeVaultIdentity,
      kind === "delete" ? 0 : PREVIEW_DELAY_MS);
    controllers.set(key, controller);
  }
  return controller;
}
