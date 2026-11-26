import type { InvitationNotice } from "$lib/api/collaboration";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { InboxNotification } from "./inbox-model";

/** The localized text of one invitation notification. */
export interface InvitationNotificationText {
  title: string;
  body: string;
  openLabel: string;
}

/**
 * The text a desktop notification shows for a received invitation. The native side leaves the names out when this
 * device hides notification content or the sender is not a contact, and then only the arrival is announced, so a
 * stranger's text never reaches the lock screen.
 *
 * @param notice The claimed notice.
 * @param t The translator.
 * @returns The title, body, and open action label.
 */
export function invitationNoticeText(notice: InvitationNotice, t: Translate): InvitationNotificationText {
  const openLabel = t("collaboration.notify.open");
  if (notice.inviterName === null) {
    return { title: t("collaboration.notify.newInvitation"), body: t("collaboration.notify.hiddenBody"), openLabel };
  }
  const body = notice.title
    ?? (notice.scopeKind === null ? t("collaboration.notify.hiddenBody") : t(`collaboration.inbox.scopeKind.${notice.scopeKind}`));
  return { title: t("collaboration.notify.received", notice.inviterName), body, openLabel };
}

/**
 * The text a desktop notification shows once a join finishes on this device.
 *
 * @param notification The finished join.
 * @param includeContent Whether this device shows names in notifications.
 * @param t The translator.
 * @returns The title, body, and open action label.
 */
export function joinedNoticeText(
  notification: InboxNotification,
  includeContent: boolean,
  t: Translate,
): InvitationNotificationText {
  return {
    title: includeContent ? t("collaboration.notify.ready", notification.title) : t("collaboration.notify.readyHidden"),
    body: "",
    openLabel: t("collaboration.notify.open"),
  };
}
