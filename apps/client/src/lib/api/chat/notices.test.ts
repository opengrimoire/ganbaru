import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseChatPersonalNotices } from "./notices";

const mention = {
  itemId: "item:1",
  conversationId: "conversation:1",
  kind: "mention",
  projectId: "project:1",
  channelId: "channel:1",
  channelName: "design",
  replyThreadId: "reply-thread:1",
  authorName: "Bob",
  preview: "Can you look at this?",
  createdAt: "2026-08-04T12:00:00.000Z",
};

describe("Chat personal notices", () => {
  beforeEach(() => { vi.spyOn(console, "warn").mockImplementation(() => undefined); });
  afterEach(() => { vi.restoreAllMocks(); });

  it("reads a mention in a reply thread and a direct message without a channel", () => {
    const direct = { ...mention, itemId: "item:2", kind: "direct", channelId: null, channelName: null, replyThreadId: null, authorName: null };
    expect(parseChatPersonalNotices([mention, direct])).toEqual([mention, direct]);
  });

  it("drops a kind the native side does not define", () => {
    expect(parseChatPersonalNotices([{ ...mention, kind: "reaction" }])).toEqual([]);
  });

  it("drops a reply thread outside a channel", () => {
    expect(parseChatPersonalNotices([{ ...mention, channelId: null }])).toEqual([]);
  });

  it("drops an oversized author name or preview", () => {
    expect(parseChatPersonalNotices([{ ...mention, authorName: "a".repeat(257) }])).toEqual([]);
    expect(parseChatPersonalNotices([{ ...mention, preview: "a".repeat(257) }])).toEqual([]);
  });

  it("drops one malformed entry and keeps the others", () => {
    const direct = { ...mention, itemId: "item:2", kind: "direct", channelId: null, channelName: null, replyThreadId: null };
    const hostile = { ...mention, itemId: "item:3", channelId: null };
    expect(parseChatPersonalNotices([mention, hostile, direct])).toEqual([mention, direct]);
    expect(console.warn).toHaveBeenCalledTimes(1);
  });

  it("refuses a result that is not a list", () => {
    expect(() => parseChatPersonalNotices({ notices: [] })).toThrow("array");
  });

  it("drops a missing item id or a malformed timestamp", () => {
    expect(parseChatPersonalNotices([{ ...mention, itemId: "" }])).toEqual([]);
    expect(parseChatPersonalNotices([{ ...mention, createdAt: "yesterday" }])).toEqual([]);
  });
});
