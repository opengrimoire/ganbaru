import { isolateText } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { NotificationItem, NotificationSource, NotificationTarget } from "$lib/notifications/model";

/**
 * Temporary design preview: fills the notifications panel with one dummy row of every kind and variant, and makes the
 * phone's sync toast cycle through every message. Turn it off, or delete this file and its two call sites, once the
 * review is done.
 */
export const NOTIFICATIONS_PREVIEW = true;

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

/** Preview rows open harmless places, since their ids name nothing real. */
const DATA: NotificationTarget = { kind: "settings", section: "data" };
const ABOUT: NotificationTarget = { kind: "settings", section: "about" };
const INBOX: NotificationTarget = { kind: "invitations", invitationId: null };
const CHAT: NotificationTarget = { kind: "chat", target: { kind: "reviewQueue" } };

function row(
  source: NotificationSource,
  id: string,
  title: string,
  detail: string | null,
  atMs: number | null,
  target: NotificationTarget,
): NotificationItem {
  const key = `${source}:preview-${id}`;
  return { key, source, title, detail, atMs, target, keys: [key] };
}

/**
 * Lists one dummy row of every notification kind, with times spread from now to last month and a few rows without a
 * time.
 *
 * @param t Translates catalog text.
 * @param nowMs The current time.
 */
export function previewNotificationItems(t: Translate, nowMs: number): NotificationItem[] {
  const name = (value: string): string => isolateText(value);
  return [
    row("invitation", "invitation", t("notifications.invitation", name("Alice")), "Thesis planning", null, INBOX),
    row("invitation", "invitation-unknown", t("notifications.invitationUnknown"), null, null, INBOX),
    row("approval", "approval", t("notifications.approval", name("Bob")), "Weekend trip", null, INBOX),
    row("approval", "approval-unknown", t("notifications.approvalUnknown"), "Reading club", null, INBOX),
    row("transfer", "transfer", t("notifications.transfer", name("Alice")), "Garden project", nowMs - 2 * HOUR_MS, INBOX),
    row("transfer", "transfer-unknown", t("notifications.transferUnknown"), null, null, INBOX),
    row("contactRequest", "contact", t("notifications.contactRequest", name("Carmen López")), null, nowMs - 30_000, { kind: "contacts" }),
    row("assignment", "answer", t("chat.notifications.titles.answer", name("Codex")), t("chat.notifications.body", name("general")), nowMs - 4 * MINUTE_MS, CHAT),
    row("assignment", "approval", t("chat.notifications.titles.approval", name("Claude")), t("chat.notifications.body", name("backend")), nowMs - 12 * MINUTE_MS, CHAT),
    row("assignment", "review", t("chat.notifications.titles.review", name("Cursor")), t("chat.notifications.body", name("design-system-and-a-rather-long-channel-name")), nowMs - 3 * HOUR_MS, CHAT),
    row("assignment", "failure", t("chat.notifications.titles.failure", name("OpenCode")), t("chat.notifications.body", name("releases")), nowMs - DAY_MS, CHAT),
    row("message", "mention", t("chat.notifications.mentionTitle", name("Alice"), name("general")), "Can you take a look at the calendar import before Friday?", nowMs - 45 * MINUTE_MS, CHAT),
    row("message", "direct", t("chat.notifications.directTitle", name("Bob")), "This is a longer direct message preview to check how the row handles text that does not fit on one line at all, even on a wide laptop window", nowMs - 26 * HOUR_MS, CHAT),
    row("note", "mention", t("notifications.noteMention", name("Alice")), "Meeting notes, December", nowMs - 3 * DAY_MS, DATA),
    row("note", "mention-unknown", t("notifications.noteMentionUnknown"), t("notes.untitled"), nowMs - 9 * DAY_MS, DATA),
    row("conflict", "conflict", t("notifications.syncConflicts"), "2 Calendar events changed on two devices", null, DATA),
    row("authority", "kit", t("notifications.recoveryKit"), null, null, DATA),
    row("authority", "contest", t("notifications.contest"), null, null, DATA),
    row("authority", "late", t("notifications.lateChanges", 3), null, nowMs - 6 * HOUR_MS, DATA),
    row("backup", "no-kit", t("notifications.backupFailed"), t("notifications.backupReason.noRecoveryKit"), nowMs - 2 * DAY_MS, DATA),
    row("backup", "folder", t("notifications.backupFailed"), t("notifications.backupReason.folderUnavailable"), nowMs - 14 * DAY_MS, DATA),
    row("backup", "failed", t("notifications.backupFailed"), t("notifications.backupReason.failed"), nowMs - 40 * DAY_MS, DATA),
    row("appUpdate", "update", t("notifications.appUpdate"), "0.2.0", null, ABOUT),
  ];
}
