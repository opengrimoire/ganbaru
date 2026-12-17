import { invoke } from "@tauri-apps/api/core";
import type { ListNotificationText } from "$lib/notifications/announcer";
import type { PhoneLabels } from "$lib/notifications/phone-labels";

/** A notifications list row as the desktop shell shows it. */
export interface ShowListNotificationRequest extends ListNotificationText {
  /** Whether the app notification sound plays with it. */
  playSound: boolean;
}

/**
 * Shows a desktop notification for rows of the notifications list. Opening it emits `list-notification-open` with the
 * target and the row key, and raises the main window.
 */
export async function showListNotification(request: ShowListNotificationRequest): Promise<void> {
  await invoke("show_list_notification", {
    title: request.title,
    body: request.body,
    openLabel: request.openLabel,
    target: request.target,
    rowKey: request.rowKey,
    playSound: request.playSound,
  });
}

/** Shows the unread count of the notifications list on the tray item that opens it. Desktop only. */
export async function setTrayUnreadNotifications(unread: number): Promise<void> {
  await invoke("tray_set_unread_notifications", { unread });
}

/**
 * Stores the phone notification text in the app language, so background passes on Android can
 * post notifications while the app is closed. Android only.
 */
export async function savePhoneNotificationLabels(labels: PhoneLabels): Promise<void> {
  await invoke("notifications_save_phone_labels", { labels });
}
