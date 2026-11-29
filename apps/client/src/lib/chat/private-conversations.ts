import type {
  NotAdded,
  NotAddedReason,
  PrivateConversation,
  PrivateConversations,
  ScopeMember,
} from "$lib/api/collaboration";
import type { ChatChannelRead, ChatDirectConversationPageRead, ChatMessageRead } from "$lib/chat/contracts";

/**
 * Whether a channel lists among its project's channels in navigation, pickers, and `#` references; a private or held
 * channel lists only in the Private section, so it appears once and never next to channels everyone in the project reads.
 */
export function listsAmongProjectChannels(channel: Pick<ChatChannelRead, "audience">): boolean {
  return channel.audience === "project";
}

/** The people a private conversation's setup step left out, so the rail names why next to it. */
export interface PrivateSetupReport {
  conversationId: string;
  notAdded: NotAdded[];
}

/** A person a private conversation lists, with the name the interface shows. */
export interface PrivatePersonLabel {
  personKey: string;
  name: string;
  admitted: boolean;
}

/** What the rail shows for one private channel or direct conversation. */
export interface PrivateConversationRow {
  conversation: PrivateConversation;
  /** The channel name, or the other person's name for a direct conversation. */
  title: string;
  /** People the conversation lists who are not admitted yet. */
  waiting: PrivatePersonLabel[];
  /**
   * Whether finishing its setup can do anything here: this person created it, its space is held or someone waits, and
   * this device may set up private conversations in the project. A founding that waits for its bind has nothing to retry.
   */
  canFinish: boolean;
  /** Whether this person may discard it: they created it and nothing of it has left this device. */
  canDiscard: boolean;
}

/** Names a person from the private conversation read, or the unknown person text when no source names them. */
function labelOf(name: string | null, unknownName: string): string {
  const trimmed = name?.trim() ?? "";
  return trimmed.length > 0 ? trimmed : unknownName;
}

/** Whether a conversation's setup is unfinished: its space is not active, or someone waits to be admitted. */
export function setupUnfinished(conversation: PrivateConversation): boolean {
  return conversation.state !== "active" || conversation.people.some((person) => !person.admitted);
}

/**
 * Presents one private conversation for the rail.
 *
 * @param canSetUp Whether this device may set up private conversations in the project, the condition every finish
 * checks first.
 */
export function privateConversationRow(
  conversation: PrivateConversation,
  unknownName: string,
  canSetUp: boolean,
): PrivateConversationRow {
  const people = conversation.people.map((person) => ({
    personKey: person.personKey,
    name: labelOf(person.name, unknownName),
    admitted: person.admitted,
  }));
  const title = conversation.kind === "channel"
    ? labelOf(conversation.name, unknownName)
    : (people[0]?.name ?? unknownName);
  return {
    conversation,
    title,
    waiting: people.filter((person) => !person.admitted),
    canFinish: canSetUp && conversation.createdBySelf && conversation.state !== "pending" && setupUnfinished(conversation),
    canDiscard: conversation.createdBySelf && conversation.state === "held",
  };
}

/** Private channels first, then direct conversations, each ordered by title in the reader's locale. */
export function privateConversationRows(
  view: PrivateConversations,
  unknownName: string,
  locale: string,
): PrivateConversationRow[] {
  const collator = new Intl.Collator(locale, { sensitivity: "base" });
  const canSetUp = view.projectShared && view.block === null;
  return view.conversations
    .map((conversation) => privateConversationRow(conversation, unknownName, canSetUp))
    .sort((left, right) => {
      if (left.conversation.kind !== right.conversation.kind) return left.conversation.kind === "channel" ? -1 : 1;
      return collator.compare(left.title, right.title) || left.conversation.conversationId.localeCompare(right.conversation.conversationId);
    });
}

/** The project members a private conversation may list: active members other than the reader, ordered by name. */
export function privateCandidates(members: readonly ScopeMember[], unknownName: string, locale: string): PrivatePersonLabel[] {
  const collator = new Intl.Collator(locale, { sensitivity: "base" });
  return members
    .filter((member) => member.status === "active" && !member.isSelf)
    .map((member) => ({ personKey: member.personKey, name: labelOf(member.name, unknownName), admitted: false }))
    .sort((left, right) => collator.compare(left.name, right.name) || left.personKey.localeCompare(right.personKey));
}

/**
 * The names of `people`, listed in the reader's locale up to `limit` names, with the rest counted by `more`.
 *
 * @param more Names how many people the list leaves out, such as "2 more".
 */
export function listedNames(
  people: readonly PrivatePersonLabel[],
  limit: number,
  more: (count: number) => string,
  locale: string,
): string {
  const shown = people.slice(0, Math.max(1, limit)).map((person) => person.name);
  const rest = people.length - shown.length;
  return new Intl.ListFormat(locale).format(rest > 0 ? [...shown, more(rest)] : shown);
}

/** How many people a setup step did not admit, by reason, so the interface names the reason that applies. */
export function notAddedCounts(notAdded: readonly NotAdded[]): Record<NotAddedReason, number> {
  const counts: Record<NotAddedReason, number> = { held: 0, founding: 0, refused: 0, not_member: 0 };
  for (const entry of notAdded) counts[entry.reason] += 1;
  return counts;
}

/** Toggles `personKey` in a picked set, refusing to grow past `max` people. */
export function togglePicked(picked: ReadonlySet<string>, personKey: string, max: number): ReadonlySet<string> {
  const next = new Set(picked);
  if (next.has(personKey)) next.delete(personKey);
  else if (next.size < max) next.add(personKey);
  return next;
}

/** The messages a direct conversation shows, oldest first, with the cursor of the page before the oldest one. */
export interface DirectConversationMessages {
  messages: ChatMessageRead[];
  previousCursor: string | null;
}

/**
 * The messages a direct conversation shows after reading its newest page `latest`, keeping the `earlier` messages
 * loaded before it. When the newest page does not reach back to the earlier messages, new messages left a gap
 * between them, so only the newest page stays and the earlier pages load again on request.
 */
export function mergeDirectConversationPage(
  earlier: DirectConversationMessages,
  latest: Pick<ChatDirectConversationPageRead, "messages" | "previousCursor">,
): DirectConversationMessages {
  const latestIds = new Set(latest.messages.map((message) => message.itemId));
  if (latest.previousCursor === null) return { messages: [...latest.messages], previousCursor: null };
  const reachesEarlier = earlier.messages.some((message) => latestIds.has(message.itemId));
  if (!reachesEarlier) return { messages: [...latest.messages], previousCursor: latest.previousCursor };
  return {
    messages: [...earlier.messages.filter((message) => !latestIds.has(message.itemId)), ...latest.messages],
    previousCursor: earlier.previousCursor,
  };
}

/** Puts the `older` page of a direct conversation before the messages it shows. */
export function prependDirectConversationPage(
  shown: DirectConversationMessages,
  older: Pick<ChatDirectConversationPageRead, "messages" | "previousCursor">,
): DirectConversationMessages {
  const shownIds = new Set(shown.messages.map((message) => message.itemId));
  return {
    messages: [...older.messages.filter((message) => !shownIds.has(message.itemId)), ...shown.messages],
    previousCursor: older.previousCursor,
  };
}
