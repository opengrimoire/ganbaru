import { chatParticipantDisplayName } from "$lib/chat/agents/participant-display";
import type {
  ChatMessageRead,
  ChatMessageReference,
  ChatReferenceTargetRead,
  ChatReplyThreadSummaryRead,
} from "$lib/chat/contracts";

export interface ChatMessageReactionParticipant {
  participantId: string;
  displayName: string;
}

export interface ChatMessageReaction {
  value: string;
  participants: readonly ChatMessageReactionParticipant[];
}

type AuthorFields = Pick<ChatMessageRead, "author" | "authorLabelSnapshot" | "sharedAuthor">;

/**
 * Whether the local person wrote a message. A shared message is judged by its verified author alone, so a row whose
 * participant id was set to the reader's id still counts as someone else's.
 */
export function isOwnMessage(message: Pick<ChatMessageRead, "author" | "sharedAuthor">): boolean {
  if (message.sharedAuthor) return message.sharedAuthor.isSelf;
  return message.author?.kind === "local_user";
}

/**
 * The identity consecutive messages group under: the verified author in a shared space, otherwise the participant
 * row. `null` never groups, as for an author this device does not know.
 */
export function messageAuthorGroupKey(message: Pick<ChatMessageRead, "author" | "sharedAuthor">): string | null {
  if (message.sharedAuthor) {
    const id = message.sharedAuthor.participantId;
    return id === null ? null : `shared:${id}`;
  }
  return message.author ? `participant:${message.author.id}` : null;
}

/** Locates the first unread message while excluding messages the local person wrote. */
export function unreadMessageStartIndex(
  messages: readonly ChatMessageRead[],
  unreadCount: number,
): number {
  let remaining = Math.max(0, Math.floor(unreadCount));
  if (remaining === 0) return messages.length;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message && isOwnMessage(message)) continue;
    remaining -= 1;
    if (remaining === 0) return index;
  }
  return 0;
}

/**
 * Who wrote a message, as the timeline draws them.
 *
 * - `participant`: a participant row this device holds, in the personal space: the local person or a local agent.
 * - `self`: the local person writing in a shared space.
 * - `person`: another person in a shared space, with the hue their avatar shows in.
 * - `published_agent`: a person's agent published in the space, with its owner.
 * - `unknown`: a shared author this device cannot name.
 * - `snapshot`: a personal-space message whose participant row is gone, named as posted.
 */
export type ChatMessageAuthorView =
  | { kind: "participant"; name: string }
  | { kind: "self"; name: string }
  | { kind: "person"; name: string; personKey: string; hue: number; left: boolean }
  | { kind: "published_agent"; name: string; ownerName: string | null; hue: number; left: boolean; ownAgent: boolean }
  | { kind: "unknown"; name: string }
  | { kind: "snapshot"; name: string };

/** A steady hue for an author known only by an id, so the same stranger keeps one color. */
function idHue(id: string): number {
  let hash = 0;
  for (let index = 0; index < id.length; index += 1) hash = (hash * 31 + id.charCodeAt(index)) >>> 0;
  return hash % 360;
}

/**
 * Describes a message's author for the timeline. A shared message uses only its verified author; the row's participant
 * and snapshot are writer claims there. The local person shows the current profile name.
 *
 * @param message The message whose author is described.
 * @param labels Profile and localized fallback labels.
 */
export function organizationalMessageAuthor(
  message: AuthorFields,
  labels: ChatMessageAuthorLabels,
): ChatMessageAuthorView {
  const { author, sharedAuthor } = message;
  const localName = labels.localProfileDisplayName.trim() || labels.you;
  if (sharedAuthor) {
    const name = sharedAuthor.displayName?.trim() || null;
    const left = sharedAuthor.standing === "left";
    if (sharedAuthor.kind === "person" && sharedAuthor.isSelf) return { kind: "self", name: localName };
    if (sharedAuthor.kind === "person" && sharedAuthor.personKey) {
      return {
        kind: "person",
        name: name ?? labels.unknownAuthor,
        personKey: sharedAuthor.personKey,
        hue: sharedAuthor.hue ?? idHue(sharedAuthor.personKey),
        left,
      };
    }
    if (sharedAuthor.kind === "published_agent" && sharedAuthor.participantId) {
      return {
        kind: "published_agent",
        name: name ?? labels.unknownAuthor,
        ownerName: sharedAuthor.isSelf ? localName : sharedAuthor.ownerName?.trim() || null,
        hue: sharedAuthor.hue ?? idHue(sharedAuthor.participantId),
        left,
        ownAgent: sharedAuthor.isSelf,
      };
    }
    return { kind: "unknown", name: name ?? labels.unknownAuthor };
  }
  if (author?.kind === "local_user" || (author && !message.authorLabelSnapshot)) {
    return { kind: "participant", name: chatParticipantDisplayName(author, labels.localProfileDisplayName, labels.you) };
  }
  if (author) return { kind: "participant", name: message.authorLabelSnapshot };
  return { kind: "snapshot", name: message.authorLabelSnapshot };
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
export function organizationalMessageAuthorName(message: AuthorFields, labels: ChatMessageAuthorLabels): string {
  return organizationalMessageAuthor(message, labels).name;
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

/** How one inline reference shows in a posted message. */
export interface InlineReferenceView {
  text: string;
  /** Whether the target is on this device, so the reference opens it. */
  available: boolean;
}

/**
 * Shows a reference under its target's current title when this device reads the target, and as unavailable under
 * its posted text when the target is not on this device. A reference with no listed target, or whose target now has
 * a blank title, keeps its posted text. Channel, task, and page links read as `#title`.
 */
export function inlineReferenceView(
  reference: ChatMessageReference,
  postedText: string,
  targets: readonly ChatReferenceTargetRead[],
): InlineReferenceView {
  const target = targets.find((entry) => entry.referenceId === reference.metadata.referenceId);
  if (!target) return { text: postedText, available: true };
  if (target.title === null) return { text: postedText, available: false };
  const title = target.title.trim();
  if (!title) return { text: postedText, available: true };
  return { text: HASH_REFERENCE_KINDS.has(reference.kind) ? `#${title}` : title, available: true };
}

/** Reference kinds whose links read as `#title`. */
const HASH_REFERENCE_KINDS: ReadonlySet<ChatMessageReference["kind"]> = new Set(["channel", "task", "notesPage"]);
