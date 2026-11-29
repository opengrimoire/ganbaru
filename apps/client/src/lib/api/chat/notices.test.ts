import { describe, expect, it } from "vitest";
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
  it("reads a mention in a reply thread and a direct message without a channel", () => {
    const direct = { ...mention, itemId: "item:2", kind: "direct", channelId: null, channelName: null, replyThreadId: null, authorName: null };
    expect(parseChatPersonalNotices([mention, direct])).toEqual([mention, direct]);
  });

  it("refuses a kind the native side does not define", () => {
    expect(() => parseChatPersonalNotices([{ ...mention, kind: "reaction" }])).toThrow("kind");
  });

  it("refuses a reply thread outside a channel", () => {
    expect(() => parseChatPersonalNotices([{ ...mention, channelId: null }])).toThrow("needs a channel");
  });

  it("refuses an oversized author name or preview", () => {
    expect(() => parseChatPersonalNotices([{ ...mention, authorName: "a".repeat(257) }])).toThrow("authorName");
    expect(() => parseChatPersonalNotices([{ ...mention, preview: "a".repeat(257) }])).toThrow("preview");
  });

  it("refuses a missing item id or a malformed timestamp", () => {
    expect(() => parseChatPersonalNotices([{ ...mention, itemId: "" }])).toThrow("itemId");
    expect(() => parseChatPersonalNotices([{ ...mention, createdAt: "yesterday" }])).toThrow("createdAt");
  });
});
