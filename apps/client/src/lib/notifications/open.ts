import { installAvailableAppUpdate } from "$lib/notifications/device-updates";
import { followNotesTarget } from "$lib/stores/notes-opener";
import { getInvitations } from "$lib/stores/invitations.svelte";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import type { NotificationTarget } from "./model";

/** Takes the person to the place a notification names. A failure is logged, since the list is already closed. */
export function openNotificationTarget(target: NotificationTarget): void {
  const settings = getSettingsLauncher();
  switch (target.kind) {
    case "invitations":
      if (target.invitationId !== null) getInvitations().highlight(target.invitationId);
      settings.open("contacts");
      return;
    case "contacts":
      settings.open("contacts");
      return;
    case "settings":
      settings.open(target.section);
      return;
    case "appUpdate":
      // A build that cannot install the update itself shows how to get it instead.
      void installAvailableAppUpdate()
        .catch((error: unknown) => {
          console.error("Failed to start the app update:", error);
          return false;
        })
        .then((handled) => {
          if (!handled) settings.open("about");
        });
      return;
    case "notes":
      followNotesTarget({ pageId: target.pageId, ...(target.blockId === null ? {} : { blockId: target.blockId }) });
      return;
    case "chat": {
      const chatTarget = target.target;
      // Chat loads on first use so the phone's list does not carry the Chat workspace.
      void import("$lib/stores/chat-opener")
        .then(({ openChatNotification }) => openChatNotification(chatTarget))
        .catch((error: unknown) => console.error("Failed to open a Chat notification:", error));
    }
  }
}
