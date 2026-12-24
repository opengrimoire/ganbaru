import type { TransferOffer } from "$lib/api/collaboration";
import type { Translate } from "$lib/i18n/translator.svelte";

/** The other person of an ownership offer. */
export function transferName(t: Translate, offer: TransferOffer): string {
  return offer.otherName ?? t("collaboration.inbox.transfers.unknownPerson");
}

/** The offered item by its title, or by its kind when this vault holds no title for it. */
export function transferItem(t: Translate, offer: TransferOffer): string {
  if (offer.title !== null) return offer.title;
  return offer.scopeKind === null ? t("collaboration.inbox.transfers.unknownItem") : t(`collaboration.inbox.transfers.item.${offer.scopeKind}`);
}

/** What an ownership offer this person received says. */
export function receivedTransferTitle(t: Translate, offer: TransferOffer): string {
  return offer.title === null && offer.scopeKind === null
    ? t("collaboration.inbox.transfers.receivedUnknownItem", transferName(t, offer))
    : t("collaboration.inbox.transfers.received", transferName(t, offer), transferItem(t, offer));
}

/** What an ownership offer this person made says. */
export function sentTransferTitle(t: Translate, offer: TransferOffer): string {
  if (offer.state === "accepted") return t("collaboration.inbox.transfers.accepted", transferName(t, offer));
  return offer.title === null
    ? t("collaboration.inbox.transfers.sentUnknownItem", transferName(t, offer))
    : t("collaboration.inbox.transfers.sent", offer.title, transferName(t, offer));
}
