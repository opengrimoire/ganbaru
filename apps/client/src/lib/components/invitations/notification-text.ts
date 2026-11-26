import type { Translate } from "$lib/i18n/translator.svelte";
import type { InboxNotification } from "./inbox-model";

/** The title and body a desktop notification shows for an inbox change. */
export function notificationText(notification: InboxNotification, t: Translate): { title: string; body: string } {
  if (notification.kind === "received") {
    return {
      title: t("collaboration.notify.received"),
      body: notification.inviterName === null
        ? t("collaboration.notify.receivedBodyUnknown", notification.title)
        : t("collaboration.notify.receivedBody", notification.inviterName, notification.title),
    };
  }
  return { title: t("collaboration.notify.joined"), body: t("collaboration.notify.joinedBody", notification.title) };
}
