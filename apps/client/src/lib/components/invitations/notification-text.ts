import type { Translate } from "$lib/i18n/translator.svelte";
import type { InboxNotification } from "./inbox-model";

/**
 * The title and body a desktop notification shows for an inbox change. An invitation from a sender with no contact
 * name shows only that one arrived, so a stranger's text never reaches the lock screen.
 */
export function notificationText(notification: InboxNotification, t: Translate): { title: string; body: string } {
  if (notification.kind === "received") {
    return notification.inviterName === null
      ? { title: t("collaboration.notify.newInvitation"), body: "" }
      : { title: t("collaboration.notify.received", notification.inviterName), body: notification.title };
  }
  return { title: t("collaboration.notify.ready", notification.title), body: "" };
}
