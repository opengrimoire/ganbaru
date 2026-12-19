import type {
  ChatChannelId,
  ChatConversationId,
  UtcTimestamp,
} from "./common";
import type {
  ChatConversationMembershipRead,
  ChatWorkAssignmentState,
} from "./organizational";

/** Who reads a channel: the project, the people admitted to its private space, or only this device until that space is founded. */
export const CHAT_CHANNEL_AUDIENCES = ["project", "private", "held"] as const;
export type ChatChannelAudience = (typeof CHAT_CHANNEL_AUDIENCES)[number];

export interface ChatChannelRead {
  id: ChatChannelId;
  conversationId: ChatConversationId;
  projectId: string;
  name: string;
  topic: string;
  isDefault: boolean;
  memberships: ChatConversationMembershipRead[];
  messageCount: number;
  unreadCount: number;
  /** New replies, after the last visit and not read in their thread, in threads the person took part in. */
  unreadReplyCount: number;
  /** Whether a failed run in one of its threads has not been seen since it failed. */
  unseenFailure: boolean;
  latestPreview: string | null;
  lastActivityAt: UtcTimestamp;
  attentionState: ChatWorkAssignmentState | null;
  revision: number;
  archivedAt: UtcTimestamp | null;
  createdAt: UtcTimestamp;
  updatedAt: UtcTimestamp;
  /** Who reads the channel. */
  audience: ChatChannelAudience;
}

export interface CreateChatChannelRequest {
  id: ChatChannelId;
  projectId: string;
  name: string;
  topic: string;
}

export interface UpdateChatChannelDetailsRequest {
  channelId: ChatChannelId;
  name: string;
  topic: string;
  expectedRevision: number;
}

/** One task or Notes page a `#` link can name, with its current title. */
export interface ChatReferenceItemRead {
  id: string;
  title: string;
}

/** The open tasks and Notes pages of one project whose titles match a `#` query. */
export interface ChatReferenceItemsRead {
  tasks: ChatReferenceItemRead[];
  pages: ChatReferenceItemRead[];
}
