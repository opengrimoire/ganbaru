import type {
  CollaborationErrorCode,
  NotAdded,
  NotAddedReason,
  PrivateConversation,
  PrivateConversationState,
  PrivateConversations,
  PrivateStart,
  ScopeMember,
} from "$lib/api/collaboration";
import type { ChatChannelRead, ChatDirectConversationPageRead, ChatMessageRead } from "$lib/chat/contracts";

/**
 * Whether a channel lists among its project's channels in navigation, pickers, and `#` references; a private or held
 * channel lists after them with its setup state, never in personal sections or the order everyone in the project shares.
 */
export function listsAmongProjectChannels(channel: Pick<ChatChannelRead, "audience">): boolean {
  return channel.audience === "project";
}

/** The people a private conversation's setup step left out, and why the step stopped short, so the rail names both. */
export interface PrivateSetupReport {
  conversationId: string;
  notAdded: NotAdded[];
  stopped: CollaborationErrorCode | null;
}

/**
 * Where a direct conversation's setup stands for the reader, so the header and the conversation say when its
 * messages reach nobody yet.
 */
export interface DirectConversationStanding {
  state: PrivateConversationState;
  /** Whether the other person is admitted, without which they do not receive the conversation yet. */
  partnerAdmitted: boolean;
  /** Whether finishing the setup can do anything from this device. */
  canFinish: boolean;
  /** The other person's public key, null when the conversation lists nobody else. */
  partnerKey: string | null;
  /** Whether the other person is no longer in the project, which leaves the conversation read only. */
  partnerLeft: boolean;
}

/** The standing of a direct conversation from its rail row. */
export function directConversationStanding(row: PrivateConversationRow): DirectConversationStanding {
  return {
    state: row.conversation.state,
    partnerAdmitted: row.waiting.length === 0,
    canFinish: row.canFinish,
    partnerKey: directPartnerKey(row.conversation),
    partnerLeft: row.conversation.partnerLeft,
  };
}

/** The public key of the other person in a direct conversation, null for a private channel or an empty listing. */
export function directPartnerKey(conversation: Pick<PrivateConversation, "kind" | "people">): string | null {
  return conversation.kind === "direct" ? (conversation.people[0]?.personKey ?? null) : null;
}

/** Whether `conversation` is a direct conversation with a person the reader blocked. */
export function directPartnerBlocked(
  conversation: Pick<PrivateConversation, "kind" | "people">,
  blockedKeys: ReadonlySet<string>,
): boolean {
  const partner = directPartnerKey(conversation);
  return partner !== null && blockedKeys.has(partner);
}

/** What a direct conversation says about its reach: nothing once it reaches the other person. */
export type DirectConversationReach = "only_this_device" | "setting_up" | "not_added" | null;

/** Whether a direct conversation's messages reach the other person yet, and if not, why. */
export function directConversationReach(standing: DirectConversationStanding): DirectConversationReach {
  if (standing.state === "held") return "only_this_device";
  if (standing.state === "pending") return "setting_up";
  return standing.partnerAdmitted ? null : "not_added";
}

/** People a setup step left out for one reason, named from the people the conversation still lists as waiting. */
export interface NotAddedGroup {
  reason: NotAddedReason;
  people: PrivatePersonLabel[];
}

/**
 * Groups the people a setup step left out by reason, keeping only people the conversation still lists as waiting and
 * naming them as the row names them, so a reason never names someone the row no longer shows. Groups keep the order
 * in which the step first named each reason.
 */
export function notAddedGroups(notAdded: readonly NotAdded[], waiting: readonly PrivatePersonLabel[]): NotAddedGroup[] {
  const byKey = new Map(waiting.map((person) => [person.personKey, person]));
  const groups = new Map<NotAddedReason, PrivatePersonLabel[]>();
  for (const entry of notAdded) {
    const person = byKey.get(entry.personKey);
    if (!person) continue;
    const people = groups.get(entry.reason) ?? [];
    if (!people.some((listed) => listed.personKey === person.personKey)) people.push(person);
    groups.set(entry.reason, people);
  }
  return [...groups].map(([reason, people]) => ({ reason, people }));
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

/**
 * The direct conversations a switcher lists, ordered by title, keeping those whose title contains `query` in the
 * reader's locale.
 */
export function directConversationRows(
  view: PrivateConversations,
  unknownName: string,
  locale: string,
  query = "",
): PrivateConversationRow[] {
  const needle = query.trim().toLocaleLowerCase(locale);
  return privateConversationRows(view, unknownName, locale).filter((row) =>
    row.conversation.kind === "direct" && (needle === "" || row.title.toLocaleLowerCase(locale).includes(needle)));
}

/** What the rail shows for one private conversation a linked computer has yet to found. */
export interface PrivateStartRow {
  start: PrivateStart;
  /** The channel name, or the other person's name for a direct conversation. */
  title: string;
}

/** Presents the starts of a project in the order the list gives, oldest first. */
export function privateStartRows(view: Pick<PrivateConversations, "starts">, unknownName: string): PrivateStartRow[] {
  return view.starts.map((start) => ({
    start,
    title: start.kind === "channel"
      ? labelOf(start.name, unknownName)
      : labelOf(start.people[0]?.name ?? null, unknownName),
  }));
}

/**
 * Whether a new private conversation here is recorded as a start that one of the person's linked computers founds,
 * rather than founded on this device.
 */
export function startsOnLinkedDesktop(view: Pick<PrivateConversations, "route">): boolean {
  return view.route === "linked_desktop";
}

/** Whether a start of the direct conversation with `personKey` waits for a linked computer or for its conversation to arrive, so asking again adds nothing. */
export function directStartWaiting(view: Pick<PrivateConversations, "starts">, personKey: string): boolean {
  return view.starts.some((start) => start.kind === "direct" && start.failure === null && start.people[0]?.personKey === personKey);
}

/** A project member a private conversation may list, with the hue of their avatar. */
export interface PrivateCandidate {
  personKey: string;
  name: string;
  /** Hue in degrees, 0 to 359. */
  hue: number;
}

/**
 * The project members a private conversation may list: active members other than the reader and the people they
 * blocked, ordered by name.
 *
 * @param blockedKeys The public keys of the people the reader blocked.
 */
export function privateCandidates(
  members: readonly ScopeMember[],
  unknownName: string,
  locale: string,
  blockedKeys: ReadonlySet<string>,
): PrivateCandidate[] {
  const collator = new Intl.Collator(locale, { sensitivity: "base" });
  return members
    .filter((member) => member.status === "active" && !member.isSelf && !blockedKeys.has(member.personKey))
    .map((member) => ({ personKey: member.personKey, name: labelOf(member.name, unknownName), hue: member.hue }))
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

/** What the newest shown message of a direct conversation waits for before it counts as read. */
export type DirectReadWait = "none" | "focus" | "end";

/**
 * Whether the reader has seen the newest shown message of a direct conversation: it must be in view, so a reader
 * scrolled up through older messages keeps it unread, and the window must have focus, so a message that arrives
 * unseen still notifies.
 *
 * @param view Whether the window has focus and whether the newest message is in view.
 */
export function directReadWait(view: { focused: boolean; latestInView: boolean }): DirectReadWait {
  if (!view.latestInView) return "end";
  if (!view.focused) return "focus";
  return "none";
}
