import type {
  NotAdded,
  NotAddedReason,
  PrivateConversation,
  PrivateConversations,
  ScopeMember,
} from "$lib/api/collaboration";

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
  /** Whether this person may finish its setup: they created it and its space or an admission is unfinished. */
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

/** Presents one private conversation for the rail. */
export function privateConversationRow(conversation: PrivateConversation, unknownName: string): PrivateConversationRow {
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
    canFinish: conversation.createdBySelf && setupUnfinished(conversation),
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
  return view.conversations
    .map((conversation) => privateConversationRow(conversation, unknownName))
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

/** How many people a setup step did not admit, by reason, so the interface names the reason that applies. */
export function notAddedCounts(notAdded: readonly NotAdded[]): Record<NotAddedReason, number> {
  const counts: Record<NotAddedReason, number> = { founding: 0, refused: 0, not_member: 0 };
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
