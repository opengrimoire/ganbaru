import type { ChatChannelRead, ChatWorkAssignmentState } from "$lib/chat/contracts";

/** What a channel row shows at its end: a count of new messages and a marker for an unseen failure. */
export interface ChatChannelUnreadBadge {
  /** Unread top-level messages plus new replies in threads the person took part in. */
  count: number;
  /** Whether a failed run in one of the channel's threads has not been seen yet. */
  failure: boolean;
}

/**
 * The count and failure marker a channel row shows.
 *
 * @param channel The channel as last read.
 */
export function channelUnreadBadge(
  channel: Pick<ChatChannelRead, "unreadCount" | "unreadReplyCount" | "unseenFailure">,
): ChatChannelUnreadBadge {
  return { count: channel.unreadCount + channel.unreadReplyCount, failure: channel.unseenFailure };
}

/**
 * Whether opening the channel should record a visit: it has unread messages, new replies, or an unseen failure.
 *
 * @param channel The channel as last read.
 */
export function channelNeedsVisit(
  channel: Pick<ChatChannelRead, "unreadCount" | "unreadReplyCount" | "unseenFailure">,
): boolean {
  const badge = channelUnreadBadge(channel);
  return badge.count > 0 || badge.failure;
}

/** The channel attention states that mark a channel row, because they wait for the person. */
export type ChatAttentionMarkerState = Extract<
  ChatWorkAssignmentState,
  "waiting_for_answer" | "waiting_for_approval" | "ready_for_review"
>;

/**
 * The marker a channel row shows for its attention state. Queued and working work stays quiet, so progress never asks
 * for attention, and failures show as the failure marker of the unread badge instead.
 */
export function channelAttentionMarker(state: ChatWorkAssignmentState | null): ChatAttentionMarkerState | null {
  switch (state) {
    case "waiting_for_answer":
    case "waiting_for_approval":
    case "ready_for_review":
      return state;
    default:
      return null;
  }
}
