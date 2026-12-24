/**
 * Deterministic Chat channel fixture in the wire shape `chat_read_channel_page` returns, so the real page parser
 * runs. Messages are numbered from 0 (oldest); a page ends at a cursor and holds the messages before it.
 */

/** A Chat channel with a growing message history. */
export interface ChatChannelFixture {
  readonly channelId: string;
  /** The number of messages the channel holds now. */
  messageCount(): number;
  /** Appends one message, as a message arriving from another participant does, and returns its item id. */
  append(): string;
  /**
   * The wire page `chat_read_channel_page` returns for these arguments: up to `limit` messages ending before
   * `cursor` (or at the newest message), oldest first, with the cursor of the page before it.
   */
  page(cursor: string | null, limit: number): Record<string, unknown>;
}

const AUTHOR = {
  id: "person:bench-author",
  kind: "local_user",
  displayName: "Bench author",
  avatar: { schemaVersion: 1, value: {} },
  revision: 1,
  archivedAt: null,
};

/** The item id of message `index`. */
export function chatMessageItemId(index: number): string {
  return `message:${String(index).padStart(6, "0")}`;
}

function wireMessage(channelId: string, index: number): Record<string, unknown> {
  const itemId = chatMessageItemId(index);
  const minute = index % 60;
  const hour = Math.floor(index / 60) % 24;
  const text = `Bench message ${index}`;
  return {
    itemId,
    conversationId: `conversation:${channelId}`,
    replyThreadId: null,
    revisionId: `revision:${itemId}`,
    revision: 1,
    author: AUTHOR,
    authorLabelSnapshot: AUTHOR.displayName,
    sharedAuthor: null,
    normalizedMarkdown: text,
    richContent: { schemaVersion: 1, value: { type: "message", content: [{ type: "text", text }] } },
    attachmentIds: [],
    references: [],
    referenceTargets: [],
    replyThread: null,
    orderKey: `m${String(index).padStart(8, "0")}`,
    editedAt: null,
    deletedAt: null,
    createdAt: `2026-08-04T${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}:00.000Z`,
    awaitingDelivery: false,
    reactions: [],
  };
}

/**
 * Builds a channel of `messageCount` messages (500 by default, the scoreboard size).
 *
 * @param channelId - The channel id the pages carry.
 * @param messageCount - How many messages the channel starts with.
 */
export function chatChannelFixture(channelId = "channel:bench", messageCount = 500): ChatChannelFixture {
  let count = messageCount;
  let revision = 1;
  return {
    channelId,
    messageCount: () => count,
    append() {
      count += 1;
      revision += 1;
      return chatMessageItemId(count - 1);
    },
    page(cursor, limit) {
      const end = cursor === null ? count : Number.parseInt(cursor, 10);
      const start = Math.max(0, end - limit);
      const messages = [];
      for (let index = start; index < end; index += 1) messages.push(wireMessage(channelId, index));
      return { channelId, messages, previousCursor: start > 0 ? String(start) : null, revision };
    },
  };
}
