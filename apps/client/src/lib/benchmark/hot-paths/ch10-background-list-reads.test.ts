// @vitest-environment jsdom

/**
 * CH10 (`interaction.md`): one organizational Chat change causes one refresh of each background list.
 *
 * Drives the real readers of the two background Chat lists the way the main window calls them for a native
 * `chat://change` notice that names organizational rows:
 * - `App.svelte` hands the change to the notification coordinator (which rereads the review queue through the shared
 *   `ChatReviewQueueController`) and to the personal notice coordinator. The notifications store's notice and review
 *   queue sources show what the window's shared reads return.
 * - The Chat store, one frame later through its native change queue, runs `handleOrganizationChange`, which rereads
 *   the shared review queue again.
 * At the pin the notifications store also read both lists itself for every change, and readers did not share reads.
 *
 * The two list commands are mocked at the API boundary; each read answers after `READ_MS` of fake time, so reads
 * overlap the way real ones do.
 *
 * Counted units: `chat_list_review_queue` and `chat_list_personal_notices` reads for one change, and for a burst of
 * `BURST` changes `BURST_SPACING_MS` apart. At the pin one change reads the review queue 3 times and the notices 2
 * times, and the burst reads them 44 and 40 times. "Done when" expects 1 read of each list for one change and at most 2 for the burst.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { reportCount } from "$lib/benchmark/bench-kit/timer";
import type { ChatChangeNotification, ChatReviewQueueRead } from "$lib/chat/contracts";
import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import {
  chatChangeKey,
  chatPersonalNoticeReads,
  chatReadClaim,
  chatReviewQueueReads,
} from "$lib/chat/notifications/background-reads";
import { attentionSignals } from "$lib/chat/notifications/gate";
import { createChatNotificationCoordinator } from "$lib/chat/notifications/desktop-coordinator";
import { createPersonalNoticeCoordinator } from "$lib/chat/notifications/personal-notices";
import { ChatQuietStatus } from "$lib/chat/notifications/quiet-status.svelte";
import { PolledSource } from "$lib/notifications/polled-source.svelte";
import { ChatReviewQueueController } from "$lib/stores/chat/review-queue-controller.svelte";

const READ_MS = 5;
const FRAME_MS = 16;
const BURST = 20;
const BURST_SPACING_MS = 5;

const reads = vi.hoisted(() => ({ reviewQueue: 0, notices: 0 }));

function later<T>(value: T): Promise<T> {
  return new Promise((resolve) => setTimeout(() => resolve(value), READ_MS));
}

const EMPTY_QUEUE: ChatReviewQueueRead = { items: [], total: 0, failureCount: 0, truncated: false };

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  listChatReviewQueue: () => {
    reads.reviewQueue += 1;
    return later(EMPTY_QUEUE);
  },
}));

vi.mock("$lib/api/chat/coordination", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat/coordination")>(),
  listChatReviewQueue: () => {
    reads.reviewQueue += 1;
    return later(EMPTY_QUEUE);
  },
}));

vi.mock("$lib/api/chat/notices", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat/notices")>(),
  listChatPersonalNotices: () => {
    reads.notices += 1;
    return later<ChatPersonalNotice[]>([]);
  },
}));

/** The main window's readers of the background Chat lists, wired as `App.svelte` and the Chat store wire them. */
function mainWindow() {
  const quietStatus = new ChatQuietStatus({ read: () => Promise.resolve({ quiet: false, reason: null, endsAt: null }) });
  const reviewQueue = new ChatReviewQueueController({ onReviewed: () => undefined });
  const notifications = createChatNotificationCoordinator({
    isThreadVisible: () => false,
    behavior: () => null,
    loadReviewQueue: (changeKey) => reviewQueue.refresh(chatReadClaim(changeKey, "desktop-notifications")),
    loadSettings: () => Promise.resolve(),
    deliver: () => undefined,
    quietStatus,
  });
  const notices = createPersonalNoticeCoordinator({
    list: (changeKey) => chatPersonalNoticeReads.request(chatReadClaim(changeKey, "notice-notifications")),
    isVisible: () => false,
    enabled: () => null,
    deliver: () => undefined,
    quietStatus,
  });
  // The notifications store's Chat sources show what the shared reads return, as its `start` subscribes them.
  const storeNotices = new PolledSource("Chat messages", () => chatPersonalNoticeReads.request());
  const storeReviewQueue = new PolledSource(
    "agent work",
    async () => attentionSignals(await chatReviewQueueReads.request()).signals,
  );
  const stops = [
    chatPersonalNoticeReads.subscribe((value) => storeNotices.observe(value)),
    chatReviewQueueReads.subscribe((value) => storeReviewQueue.observe(attentionSignals(value).signals)),
  ];

  return {
    storeNotices,
    storeReviewQueue,
    /** One native change notice, as the main window and its Chat store receive it. */
    change(notification: ChatChangeNotification): void {
      // App.svelte `handleChatChangeForNotifications`.
      const changeKey = chatChangeKey(notification);
      notifications.handleChange(notification.changedProjectionKeys, changeKey);
      notices.refresh(changeKey);
      // The Chat store's native change queue runs `handleOrganizationChange` with the same key on the next frame.
      setTimeout(() => void reviewQueue.refresh(chatReadClaim(changeKey, "chat-store")), FRAME_MS);
    },
    dispose(): void {
      for (const stop of stops) stop();
      notifications.dispose();
      notices.dispose();
    },
  };
}

function organizationalChange(threadId: string, sequence: number): ChatChangeNotification {
  return {
    threadId,
    sequence,
    sinceSequence: sequence,
    revision: sequence,
    changedProjectionKeys: ["organizational"],
  };
}

async function countReads(changes: number): Promise<{ reviewQueue: number; notices: number }> {
  const window = mainWindow();
  const threadId = `thread:bench-${changes}`;
  await vi.advanceTimersByTimeAsync(1_000);
  reads.reviewQueue = 0;
  reads.notices = 0;
  for (let index = 0; index < changes; index += 1) {
    window.change(organizationalChange(threadId, index + 1));
    await vi.advanceTimersByTimeAsync(BURST_SPACING_MS);
  }
  await vi.advanceTimersByTimeAsync(2_000);
  expect(window.storeNotices.phase).toBe("ready");
  expect(window.storeReviewQueue.phase).toBe("ready");
  window.dispose();
  return { reviewQueue: reads.reviewQueue, notices: reads.notices };
}

describe("CH10: background Chat list reads per change", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("reads each background list once for one change and at most twice for a burst", async () => {
    const single = await countReads(1);
    const burst = await countReads(BURST);
    reportCount("CH10 one organizational change", single);
    reportCount(`CH10 burst of ${BURST} changes`, burst);
    expect(single).toEqual({ reviewQueue: 1, notices: 1 });
    expect(burst).toEqual({ reviewQueue: 2, notices: 2 });
  });
});
