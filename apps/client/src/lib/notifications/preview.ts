import { isolateText } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import type {
  NotificationAgent,
  NotificationItem,
  NotificationPerson,
  NotificationSource,
  NotificationTarget,
} from "$lib/notifications/model";

/**
 * Temporary design preview: fills the notifications panel with one dummy row of every kind and variant. Turn it off,
 * or delete this file and its call site, once the review is done.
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

const ALICE: NotificationPerson = { key: "preview-key-alice", name: "Alice", color: null };
const BOB: NotificationPerson = { key: "preview-key-bob", name: "Bob", color: null };
const CARMEN: NotificationPerson = { key: "preview-key-carmen", name: "Carmen", color: 14 };

function row(
  source: NotificationSource,
  id: string,
  title: string,
  detail: string,
  person: NotificationPerson | null,
  atMs: number | null,
  target: NotificationTarget,
  agent: NotificationAgent | null = null,
): NotificationItem {
  const key = `${source}:preview-${id}`;
  return { key, source, title, detail, person, agent, atMs, target, keys: [key] };
}

/**
 * Lists one dummy row of every notification kind, with times spread from now to last month and the standing
 * conditions without a time.
 *
 * @param t Translates catalog text.
 * @param nowMs The current time.
 */
export function previewNotificationItems(t: Translate, nowMs: number): NotificationItem[] {
  const name = (value: string): string => isolateText(value);
  return [
    row("invitation", "invitation", t("notifications.invitation", name("Alice")), "Thesis planning", ALICE, nowMs - 20_000, INBOX),
    row("invitation", "invitation-unknown", t("notifications.invitationUnknown"), t("collaboration.inbox.scopeKind.notes_page"), null, nowMs - 5 * DAY_MS, INBOX),
    row("approval", "approval", t("notifications.approval", name("Bob")), "Weekend trip", BOB, nowMs - 8 * MINUTE_MS, INBOX),
    row("approval", "approval-unknown", t("notifications.approvalUnknown"), "Reading club", null, nowMs - 2 * DAY_MS, INBOX),
    row("transfer", "transfer", t("notifications.transfer", name("Alice")), "Garden project", ALICE, nowMs - 2 * HOUR_MS, INBOX),
    row("transfer", "transfer-unknown", t("notifications.transferUnknown"), t("notifications.sharedItem"), null, nowMs - 4 * DAY_MS, INBOX),
    row("contactRequest", "contact", t("notifications.contactRequest", name("Carmen")), "Carmen López", CARMEN, nowMs - 30_000, { kind: "contacts" }),
    row("contactRequest", "contact-no-name", t("notifications.contactRequest", name("Dana")), t("notifications.contactRequestDetail"), { key: "preview-key-dana", name: "Dana", color: null }, nowMs - 3 * HOUR_MS, { kind: "contacts" }),
    row("assignment", "answer", t("chat.notifications.titles.answer", name("Opus")), t("chat.notifications.body", name("general")), null, nowMs - 4 * MINUTE_MS, CHAT, { name: "Opus", iconFamilyId: "claude" }),
    row("assignment", "approval", t("chat.notifications.titles.approval", name("Sol")), t("chat.notifications.bodyWithReason", name("backend"), "Wants to run the migrations"), null, nowMs - 12 * MINUTE_MS, CHAT, { name: "Sol", iconFamilyId: "codex" }),
    row("assignment", "review", t("chat.notifications.titles.review", name("Atlas")), t("chat.notifications.body", name("design-system-and-a-rather-long-channel-name")), null, nowMs - 3 * HOUR_MS, CHAT, { name: "Atlas", iconFamilyId: "cursor" }),
    row("assignment", "failure", t("chat.notifications.titles.failure", name("Sonnet")), t("chat.notifications.body", name("releases")), null, nowMs - DAY_MS, CHAT, { name: "Sonnet", iconFamilyId: "claude" }),
    row("message", "mention", t("chat.notifications.mentionTitle", name("Alice"), name("general")), "Can you take a look at the calendar import before Friday?", ALICE, nowMs - 45 * MINUTE_MS, CHAT),
    row("message", "direct", t("chat.notifications.directTitle", name("Bob")), "This is a longer direct message preview to check how the row handles text that does not fit on one line at all, even on a wide laptop window", BOB, nowMs - 26 * HOUR_MS, CHAT),
    row("message", "direct-empty", t("chat.notifications.directTitle", name("Bob")), t("chat.notifications.messageBody"), BOB, nowMs - 30 * HOUR_MS, CHAT),
    row("note", "mention", t("notifications.noteMention", name("Alice")), "Meeting notes, December", ALICE, nowMs - 3 * DAY_MS, DATA),
    row("note", "mention-unknown", t("notifications.noteMentionUnknown"), t("notes.untitled"), null, nowMs - 9 * DAY_MS, DATA),
    row("conflict", "conflict", t("notifications.syncConflicts"), "2 Calendar events changed on two devices", null, null, DATA),
    row("authority", "kit", t("notifications.recoveryKit"), t("notifications.recoveryKitDetail"), null, null, DATA),
    row("authority", "contest", t("notifications.contest"), t("notifications.contestDetail"), null, null, DATA),
    row("authority", "late", t("notifications.lateChanges", 3), t("notifications.lateChangesFrom", name("Old phone")), null, nowMs - 6 * HOUR_MS, DATA),
    row("authority", "late-many", t("notifications.lateChanges", 12), t("notifications.lateChangesFromRemoved"), null, nowMs - 7 * DAY_MS, DATA),
    row("backup", "no-kit", t("notifications.backupFailed"), t("notifications.backupReason.noRecoveryKit"), null, nowMs - 2 * DAY_MS, DATA),
    row("backup", "folder", t("notifications.backupFailed"), t("notifications.backupReason.folderUnavailable"), null, nowMs - 14 * DAY_MS, DATA),
    row("backup", "failed", t("notifications.backupFailed"), t("notifications.backupReason.failed"), null, nowMs - 40 * DAY_MS, DATA),
    row("appUpdate", "update", t("notifications.appUpdate"), t("notifications.appUpdateDetail", "0.2.0"), null, null, ABOUT),
  ];
}
