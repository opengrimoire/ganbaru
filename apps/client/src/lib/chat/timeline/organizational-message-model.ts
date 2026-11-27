import { chatParticipantDisplayName } from "$lib/chat/agents/participant-display";
import type { ChatMessageRead, ChatReplyThreadSummaryRead } from "$lib/chat/contracts";

export interface ChatMessageReactionParticipant {
  participantId: string;
  displayName: string;
}

export interface ChatMessageReaction {
  value: string;
  participants: readonly ChatMessageReactionParticipant[];
}

/** Locates the first unread message while excluding messages authored by the local user. */
export function unreadMessageStartIndex(
  messages: readonly ChatMessageRead[],
  unreadCount: number,
): number {
  let remaining = Math.max(0, Math.floor(unreadCount));
  if (remaining === 0) return messages.length;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    if (messages[index]?.author?.kind === "local_user") continue;
    remaining -= 1;
    if (remaining === 0) return index;
  }
  return 0;
}

/** Localized and profile labels the author name of a message falls back to. */
export interface ChatMessageAuthorLabels {
  /** Current folder-local profile display name. */
  localProfileDisplayName: string;
  /** Localized name of the local person when the profile name is empty. */
  you: string;
  /** Localized name of a shared-space author this device knows no name for. */
  unknownAuthor: string;
}

/**
 * Resolves the name shown for a message's author.
 *
 * The local person shows the current profile name. A message of a shared space shows the verified author's known name, or a neutral label, and never the snapshot, which any member who posts could set to another person's name. A personal-space message keeps the name it was posted under.
 *
 * @param message The message whose author is named.
 * @param labels Profile and localized fallback labels.
 * @returns The author name to display.
 */
export function organizationalMessageAuthorName(
  message: Pick<ChatMessageRead, "author" | "authorLabelSnapshot" | "sharedAuthor">,
  labels: ChatMessageAuthorLabels,
): string {
  const { author, sharedAuthor } = message;
  if (author?.kind === "local_user") {
    return chatParticipantDisplayName(author, labels.localProfileDisplayName, labels.you);
  }
  if (sharedAuthor) return sharedAuthor.displayName?.trim() || labels.unknownAuthor;
  if (author && !message.authorLabelSnapshot) {
    return chatParticipantDisplayName(author, labels.localProfileDisplayName, labels.you);
  }
  return message.authorLabelSnapshot;
}

/** Rich content key the native side sets when it shortened a projected message to fit shared history. */
const TRUNCATED_RICH_CONTENT_KEY = "truncated";

/** Returns whether the message text or details were shortened, so the full text is only in local run history. */
export function isTruncatedChatMessage(message: Pick<ChatMessageRead, "richContent">): boolean {
  const value = message.richContent.value;
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  return value[TRUNCATED_RICH_CONTENT_KEY] === true;
}

/** Applies the latest reply-thread summary to its root message when it is loaded. */
export function applyReplyThreadSummary(
  messages: readonly ChatMessageRead[],
  summary: ChatReplyThreadSummaryRead,
): ChatMessageRead[] {
  return messages.map((message) => message.replyThread?.id === summary.id
    ? { ...message, replyThread: summary }
    : message);
}

/** Returns whether a picker value is supported by message reactions. */
export function isChatMessageReactionValue(value: string): boolean {
  const normalized = value.trim();
  return (normalized.startsWith("emoji:") && normalized.slice("emoji:".length).trim().length > 0)
    || (normalized.startsWith("custom-emoji:") && normalized.slice("custom-emoji:".length).trim().length > 0);
}

/** Adds or removes one participant from a reaction without disturbing other participants. */
export function toggleChatMessageReactionParticipant(
  reactions: readonly ChatMessageReaction[],
  value: string,
  participant: ChatMessageReactionParticipant,
): ChatMessageReaction[] {
  const normalizedValue = value.trim();
  if (!isChatMessageReactionValue(normalizedValue)) return [...reactions];
  const reactionIndex = reactions.findIndex((reaction) => reaction.value === normalizedValue);
  if (reactionIndex < 0) {
    return [...reactions, { value: normalizedValue, participants: [participant] }];
  }

  const reaction = reactions[reactionIndex];
  if (!reaction) return [...reactions];
  const alreadySelected = reaction.participants.some(
    (entry) => entry.participantId === participant.participantId,
  );
  const participants = alreadySelected
    ? reaction.participants.filter((entry) => entry.participantId !== participant.participantId)
    : [...reaction.participants, participant];
  if (participants.length === 0) {
    return reactions.filter((_, index) => index !== reactionIndex);
  }
  return reactions.map((entry, index) => index === reactionIndex
    ? { ...entry, participants }
    : entry);
}
