import { describe, expect, it } from "vitest";
import { channelAttentionMarker, channelNeedsVisit, channelUnreadBadge } from "./model";

describe("channelUnreadBadge", () => {
  it("adds new replies to unread top-level messages", () => {
    expect(channelUnreadBadge({ unreadCount: 2, unreadReplyCount: 3, unseenFailure: false })).toEqual({
      count: 5,
      failure: false,
    });
  });

  it("marks an unseen failure even when nothing else is new", () => {
    expect(channelUnreadBadge({ unreadCount: 0, unreadReplyCount: 0, unseenFailure: true })).toEqual({
      count: 0,
      failure: true,
    });
  });
});

describe("channelNeedsVisit", () => {
  it("records a visit for unread messages, new replies, or an unseen failure", () => {
    expect(channelNeedsVisit({ unreadCount: 1, unreadReplyCount: 0, unseenFailure: false })).toBe(true);
    expect(channelNeedsVisit({ unreadCount: 0, unreadReplyCount: 1, unseenFailure: false })).toBe(true);
    expect(channelNeedsVisit({ unreadCount: 0, unreadReplyCount: 0, unseenFailure: true })).toBe(true);
  });

  it("leaves a quiet channel alone", () => {
    expect(channelNeedsVisit({ unreadCount: 0, unreadReplyCount: 0, unseenFailure: false })).toBe(false);
  });
});

describe("channelAttentionMarker", () => {
  it("marks the states that wait for the person, leaving failures to the unread badge", () => {
    expect(channelAttentionMarker("waiting_for_answer")).toBe("waiting_for_answer");
    expect(channelAttentionMarker("waiting_for_approval")).toBe("waiting_for_approval");
    expect(channelAttentionMarker("ready_for_review")).toBe("ready_for_review");
    expect(channelAttentionMarker("failed")).toBeNull();
  });

  it("keeps progress and settled work quiet", () => {
    expect(channelAttentionMarker("queued")).toBeNull();
    expect(channelAttentionMarker("working")).toBeNull();
    expect(channelAttentionMarker("completed")).toBeNull();
    expect(channelAttentionMarker("cancelled")).toBeNull();
    expect(channelAttentionMarker(null)).toBeNull();
  });
});
