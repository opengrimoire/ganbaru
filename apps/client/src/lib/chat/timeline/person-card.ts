import type { ChatConversationPersonRead } from "$lib/chat/contracts";
import type { ContactRequest } from "$lib/api/contacts";
import { keyHue } from "$lib/components/sharing/person-color";
import type { ChatMessageAuthorView } from "./organizational-message-model";

/** Where a person stands in the conversation a card is opened from; `unknown` while their standing is still read. */
export type ChatPersonStanding = "member" | "left" | "absent" | "unknown";

/** Another person, or another person's published agent, that a Chat identity card describes. */
export type ChatPersonCardSubject =
  | {
    kind: "person";
    /** The contact name this device keeps, else the name the person publishes. */
    name: string;
    /** The name the person publishes in the space, null when unknown. */
    publishedName: string | null;
    /** The full name the person shares in the space, null when they share none or it is unknown. */
    fullName: string | null;
    /** The person's public key as text, null when this device does not know it. */
    personKey: string | null;
    hue: number;
    standing: ChatPersonStanding;
  }
  | { kind: "published_agent"; name: string; ownerName: string | null; hue: number; left: boolean };

/**
 * The card subject of a message author who is another person or a published agent, or `null` for authors that open
 * the local identity card or none.
 *
 * @param author The author as the timeline presents it.
 */
export function authorPersonCardSubject(author: ChatMessageAuthorView): ChatPersonCardSubject | null {
  if (author.kind === "person") {
    return {
      kind: "person",
      name: author.name,
      publishedName: author.publishedName,
      fullName: author.fullName,
      personKey: author.personKey,
      hue: author.hue,
      standing: author.left ? "left" : "member",
    };
  }
  if (author.kind === "published_agent") {
    return { kind: "published_agent", name: author.name, ownerName: author.ownerName, hue: author.hue, left: author.left };
  }
  return null;
}

/**
 * The card subject of a person mention. Before the conversation's people are read, the mention shows the name it was
 * posted with and an unknown standing; a person no longer among them is absent.
 *
 * @param participantId The mentioned person's participant id.
 * @param label The name the mention was posted with.
 * @param people The people who read the conversation, or `null` while they are not read.
 */
export function mentionPersonCardSubject(
  participantId: string,
  label: string,
  people: readonly ChatConversationPersonRead[] | null,
): ChatPersonCardSubject {
  const postedName = label.replace(/^@/u, "").trim() || participantId;
  const fallback: ChatPersonCardSubject = {
    kind: "person",
    name: postedName,
    publishedName: null,
    fullName: null,
    personKey: null,
    hue: keyHue(participantId),
    standing: people === null ? "unknown" : "absent",
  };
  const person = people?.find((entry) => entry.participantId === participantId && !entry.isSelf);
  if (!person) return fallback;
  return {
    kind: "person",
    name: person.displayName?.trim() || postedName,
    publishedName: person.publishedName?.trim() || null,
    fullName: person.fullName?.trim() || null,
    personKey: person.personKey,
    hue: person.hue ?? (person.personKey ? keyHue(person.personKey) : keyHue(participantId)),
    standing: "member",
  };
}

/**
 * The published name a card shows beside the person's name, only when it reads differently, such as a contact saved
 * under a nickname.
 *
 * @param name The name the card leads with.
 * @param publishedName The name the person publishes, or `null`.
 */
export function differingPublishedName(name: string, publishedName: string | null): string | null {
  const published = publishedName?.trim();
  if (!published) return null;
  return published.toLocaleLowerCase() === name.trim().toLocaleLowerCase() ? null : published;
}

/**
 * The avatar view of a card subject, drawn the same way as the person's message avatars.
 *
 * @param subject The card subject.
 */
export function personCardAvatar(subject: ChatPersonCardSubject): ChatMessageAuthorView {
  if (subject.kind === "published_agent") {
    return { ...subject, ownAgent: false };
  }
  if (subject.personKey === null) return { kind: "unknown", name: subject.name };
  return {
    kind: "person",
    name: subject.name,
    publishedName: subject.publishedName,
    fullName: subject.fullName,
    personKey: subject.personKey,
    hue: subject.hue,
    left: subject.standing === "left",
  };
}

/**
 * Whether the card may offer a direct conversation with the person: a current member whose key is known and whom the
 * reader has not blocked, outside a direct conversation. The project must still allow private conversations on this
 * device.
 *
 * @param subject The card subject.
 * @param inDirectConversation Whether the card opens inside a direct conversation.
 * @param blockedKeys The public keys of the people the reader blocked.
 */
export function canOfferDirectMessage(
  subject: ChatPersonCardSubject,
  inDirectConversation: boolean,
  blockedKeys: ReadonlySet<string>,
): boolean {
  return !inDirectConversation
    && subject.kind === "person"
    && subject.standing === "member"
    && subject.personKey !== null
    && !blockedKeys.has(subject.personKey);
}

/** Whether a card offers to block the person, to unblock them, or neither. */
export type PersonBlockOffer = "block" | "unblock" | null;

/**
 * The block action a card offers: any person whose key is known, whatever their standing, and never a published
 * agent, whose owner's card carries the action.
 *
 * @param subject The card subject.
 * @param blockedKeys The public keys of the people the reader blocked.
 */
export function personBlockOffer(subject: ChatPersonCardSubject, blockedKeys: ReadonlySet<string>): PersonBlockOffer {
  if (subject.kind !== "person" || subject.personKey === null) return null;
  return blockedKeys.has(subject.personKey) ? "unblock" : "block";
}

/** What a card offers about adding the person as a contact, with the pending request it acts on. */
export type PersonContactOffer =
  | { kind: "add"; personKey: string }
  | { kind: "sent"; request: ContactRequest }
  | { kind: "received"; request: ContactRequest };

/** The reader's contacts as a card weighs them. */
export interface PersonContactsView {
  /** The public keys of the reader's contacts. */
  contactKeys: ReadonlySet<string>;
  /** The public keys of the people the reader blocked. */
  blockedKeys: ReadonlySet<string>;
  /** The reader's pending requests, sent and received. */
  pendingRequests: readonly ContactRequest[];
}

/**
 * The contact action a card offers: answering a request the person sent, cancelling one the reader sent, or adding a
 * current member whose key is known. A contact, a blocked person, and a published agent get none.
 *
 * @param subject The card subject.
 * @param view The reader's contacts, blocks, and pending requests.
 */
export function personContactOffer(subject: ChatPersonCardSubject, view: PersonContactsView): PersonContactOffer | null {
  if (subject.kind !== "person" || subject.personKey === null) return null;
  const personKey = subject.personKey;
  if (view.contactKeys.has(personKey) || view.blockedKeys.has(personKey)) return null;
  const pending = view.pendingRequests.filter((request) => request.publicKey === personKey && request.state === "pending");
  const received = pending.find((request) => request.direction === "received");
  if (received) return { kind: "received", request: received };
  const sent = pending.find((request) => request.direction === "sent");
  if (sent) return { kind: "sent", request: sent };
  return subject.standing === "member" ? { kind: "add", personKey } : null;
}
