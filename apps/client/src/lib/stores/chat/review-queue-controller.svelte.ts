import * as chatApi from "$lib/api/chat";
import type { ChatChannelId, ChatReviewQueueRead, ChatWorkAssignmentId } from "$lib/chat/contracts";
import { chatErrorCode, chatErrorMessage } from "$lib/chat/error-presentation";
import {
  chatReviewQueueReads,
  type ChatReadClaim,
  type CoalescedRead,
} from "$lib/chat/notifications/background-reads";
import { translate } from "$lib/i18n/translator.svelte";
import {
  batchAcceptCandidates,
  summarizeBatchAccept,
  type ChatBatchAcceptOutcome,
  type ChatBatchAcceptSummary,
} from "$lib/chat/review-queue/model";

export interface ChatReviewQueueControllerOptions {
  /** Called after a batch accept recorded at least one outcome, with the channels it touched. */
  onReviewed: (channelIds: ChatChannelId[]) => void;
  /** The queue reads to share; the window's shared reads by default. */
  reads?: CoalescedRead<ChatReviewQueueRead>;
}

/**
 * Owns the vault-wide review queue: the assignments that wait for the person across every
 * project. It always reads every project, because the rail and the notification gate both need
 * the whole queue.
 */
export class ChatReviewQueueController {
  /** The last queue read, or `null` before the first read succeeds. */
  queue = $state<ChatReviewQueueRead | null>(null);
  /** Why the last refresh failed, while the previous queue stays shown. */
  error = $state<string | null>(null);

  private generation = 0;
  /** The read `queue` holds, so callers that shared a read apply it once. */
  private appliedRead: ChatReviewQueueRead | null = null;
  private readonly reads: CoalescedRead<ChatReviewQueueRead>;

  constructor(private readonly options: ChatReviewQueueControllerOptions) {
    this.reads = options.reads ?? chatReviewQueueReads;
  }

  /** Forgets the queue of the previous vault and drops pending reads. */
  reset(): void {
    this.generation += 1;
    this.queue = null;
    this.appliedRead = null;
    this.error = null;
  }

  /**
   * Rereads the queue through the shared reads, so every reader of one change shares a read and a
   * burst of changes costs two reads. Shared reads settle in the order they started, so each
   * result is newer than the one before. A failed read keeps the previous queue and sets `error`.
   *
   * @param claim The reader and native change notice that asked for the read, when a notice did.
   */
  async refresh(claim: ChatReadClaim | null = null): Promise<void> {
    const generation = this.generation;
    try {
      const queue = await this.reads.request(claim);
      if (generation !== this.generation) return;
      if (queue !== this.appliedRead) {
        this.appliedRead = queue;
        this.queue = queue;
      }
      this.error = null;
    } catch (error: unknown) {
      if (generation !== this.generation) return;
      console.error("Chat review queue could not be read", error);
      this.error = chatErrorMessage(error, translate("chatErrors.actions.reviewQueueAction"));
    }
  }

  /**
   * Accepts the selected reviews one at a time, each against the revision the queue showed, then
   * rereads the queue once. Every accept is its own transaction, so a partial batch keeps what
   * was recorded.
   */
  async acceptReviewItems(ids: readonly ChatWorkAssignmentId[]): Promise<ChatBatchAcceptSummary> {
    const candidates = batchAcceptCandidates(this.queue?.items ?? [], new Set(ids));
    const results: ChatBatchAcceptOutcome[] = [];
    const reviewedChannelIds = new Set<ChatChannelId>();
    for (const item of candidates) {
      try {
        await chatApi.reviewChatAssignment(item.assignmentId, item.revision, { kind: "accept" });
        results.push("accepted");
        reviewedChannelIds.add(item.channelId);
      } catch (error: unknown) {
        if (chatErrorCode(error) === "stale_revision") {
          results.push("stale");
        } else {
          console.error("Chat review could not be accepted", error);
          results.push("failed");
        }
      }
    }
    if (reviewedChannelIds.size > 0) this.options.onReviewed([...reviewedChannelIds]);
    await this.refresh();
    return summarizeBatchAccept(results);
  }
}
