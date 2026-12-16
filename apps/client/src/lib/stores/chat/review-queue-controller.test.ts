import { beforeEach, describe, expect, it, vi } from "vitest";
import { en } from "$lib/i18n/messages/en";
import type {
  ChatReviewQueueItemRead,
  ChatReviewQueueKind,
  ChatReviewQueueRead,
} from "$lib/chat/contracts";
import { CoalescedRead } from "$lib/chat/notifications/background-reads";
import { ChatReviewQueueController } from "./review-queue-controller.svelte";

const api = vi.hoisted(() => ({
  listReviewQueue: vi.fn<(projectId: string | null) => Promise<ChatReviewQueueRead>>(),
}));

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  listChatReviewQueue: api.listReviewQueue,
}));

function item(id: string, kind: ChatReviewQueueKind): ChatReviewQueueItemRead {
  return {
    assignmentId: id,
    revision: 4,
    kind,
    projectId: "project:one",
    projectName: "One",
    projectPicture: { color: null, iconName: null, iconShown: false, image: null },
    channelId: "channel:one",
    channelName: "general",
    replyThreadId: `reply-thread:${id}`,
    agentParticipantId: "participant:agent",
    agentDisplayName: "Builder",
    stateReason: null,
    changedFileCount: 1,
    executedHere: true,
    updatedAt: "2026-11-12T10:00:00.000Z",
  };
}

/** Shared reads with no least interval, so sequential refreshes read at once. */
function unthrottledReads(): CoalescedRead<ChatReviewQueueRead> {
  return new CoalescedRead(() => api.listReviewQueue(null), () => null, 0);
}

function queueOf(items: ChatReviewQueueItemRead[]): ChatReviewQueueRead {
  return { items, total: items.length, failureCount: 0, truncated: false };
}

/** A promise with its resolver exposed, so a test controls when a read finishes. */
function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

describe("ChatReviewQueueController", () => {
  beforeEach(() => {
    api.listReviewQueue.mockReset();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("coalesces a burst of refreshes into one running read and one queued read", async () => {
    const controller = new ChatReviewQueueController({ reads: unthrottledReads() });
    const first = deferred<ChatReviewQueueRead>();
    const second = deferred<ChatReviewQueueRead>();
    api.listReviewQueue.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const running = controller.refresh();
    const queuedA = controller.refresh();
    const queuedB = controller.refresh();
    expect(api.listReviewQueue).toHaveBeenCalledTimes(1);

    first.resolve(queueOf([item("assignment:first", "review")]));
    await running;
    second.resolve(queueOf([item("assignment:second", "failure")]));
    await Promise.all([queuedA, queuedB]);

    expect(api.listReviewQueue).toHaveBeenCalledTimes(2);
    expect(api.listReviewQueue).toHaveBeenCalledWith(null);
    expect(controller.queue?.items.map((entry) => entry.assignmentId)).toEqual(["assignment:second"]);
  });

  it("keeps the previous queue and reports an error when a refresh fails", async () => {
    const controller = new ChatReviewQueueController({ reads: unthrottledReads() });
    api.listReviewQueue.mockResolvedValueOnce(queueOf([item("assignment:kept", "review")]));
    await controller.refresh();
    api.listReviewQueue.mockRejectedValueOnce(new Error("Database is locked"));

    await controller.refresh();

    expect(controller.queue?.items.map((entry) => entry.assignmentId)).toEqual(["assignment:kept"]);
    expect(controller.error).toBe(en.chatErrors.actions.reviewQueueAction);

    api.listReviewQueue.mockResolvedValueOnce(queueOf([]));
    await controller.refresh();
    expect(controller.error).toBeNull();
    expect(controller.queue?.total).toBe(0);
  });

  it("ignores a read that finishes after a vault reset", async () => {
    const controller = new ChatReviewQueueController({ reads: unthrottledReads() });
    const stale = deferred<ChatReviewQueueRead>();
    api.listReviewQueue.mockReturnValueOnce(stale.promise);

    const pending = controller.refresh();
    controller.reset();
    stale.resolve(queueOf([item("assignment:old-vault", "review")]));
    await pending;

    expect(controller.queue).toBeNull();
  });
});
