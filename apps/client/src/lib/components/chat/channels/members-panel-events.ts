/** Window event asking the Chat header to show the members dialog of a channel. */
export const CHAT_OPEN_MEMBERS_EVENT = "ganbaru:chat-open-members";

export interface ChatOpenMembersDetail {
  readonly channelId: string;
  /** Opens the agent picker with the dialog. */
  readonly addMembers: boolean;
}

/** Validates the untyped detail of a members dialog event. */
export function readChatOpenMembersDetail(event: Event): ChatOpenMembersDetail | null {
  if (!(event instanceof CustomEvent) || typeof event.detail !== "object" || event.detail === null) return null;
  const detail: Record<string, unknown> = event.detail;
  if (typeof detail.channelId !== "string") return null;
  return { channelId: detail.channelId, addMembers: detail.addMembers === true };
}
