import type { ContactCardData, ContactsError, ContactsErrorCode, LocalIdentity } from "$lib/api/contacts";
import type { Translate } from "$lib/i18n/translator.svelte";

export type ContactsMutationErrorKey = "revisionConflict" | "identityPending" | "failed";

/** Which contacts error sentence explains a failed mutation. */
export function contactsMutationErrorKey(code: ContactsErrorCode): ContactsMutationErrorKey {
  switch (code) {
    case "revision_conflict":
      return "revisionConflict";
    case "identity_unavailable":
      return "identityPending";
    default:
      return "failed";
  }
}

/**
 * The sentence that explains why a contact request could not be sent.
 *
 * @param t The translator.
 * @param code The error code the send failed with.
 */
export function describeContactSendError(t: Translate, code: ContactsErrorCode): string {
  switch (code) {
    case "invalid_card":
      return t("contacts.addContact.invalid");
    case "card_revoked":
      return t("contacts.addContact.revoked");
    case "recipient_unreachable":
      return t("contacts.addContact.unreachable");
    case "mailbox_full":
      return t("contacts.addContact.mailboxFull");
    case "own_mailbox_missing":
      return t("contacts.addContact.ownMailboxMissing");
    case "key_unavailable":
      return t("contacts.card.keyPending");
    case "identity_unavailable":
      return t("contacts.addContact.identityPending");
    case "profile_incomplete":
      return t("contacts.card.profileIncomplete");
    default:
      return t("contacts.addContact.failed");
  }
}

/**
 * The sentence that explains why this person has no contact code.
 *
 * @param t The translator.
 * @param code The error code loading the card failed with.
 */
export function describeCardError(t: Translate, code: ContactsErrorCode): string {
  switch (code) {
    case "profile_incomplete":
      return t("contacts.card.profileIncomplete");
    case "key_unavailable":
      return t("contacts.card.keyPending");
    case "identity_unavailable":
      return t("contacts.card.identityPending");
    default:
      return t("contacts.card.loadFailed");
  }
}

/** What the contacts store knows about this person's own contact code. */
interface OwnCodeState {
  readonly card: Pick<ContactCardData, "endpointHint" | "hasMailbox"> | null;
  readonly cardError: Pick<ContactsError, "code"> | null;
  readonly identity: Pick<LocalIdentity, "privateKeyAvailable"> | null;
}

/** Why this person's own contact code is missing or why nobody can use it yet, or null when it works. */
export function ownCodeProblem(t: Translate, { card, cardError, identity }: OwnCodeState): string | null {
  if (cardError) return describeCardError(t, cardError.code);
  if (identity && !identity.privateKeyAvailable) return t("contacts.card.keyPending");
  if (card && card.endpointHint === "" && !card.hasMailbox) return t("contacts.card.unreachable");
  return null;
}
