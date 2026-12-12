import type { AutomaticBackupFailureKind } from "$lib/vault/automatic-backup";
import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import type { PendingApproval, ReceivedInvitation, TransferOffer } from "$lib/api/collaboration";
import type { ContactRequest } from "$lib/api/contacts";
import type { RecentNotesMention } from "$lib/api/notes/collaboration";
import type { SyncContest, SyncLateChange } from "$lib/api/sync";
import { fitTargetTitle, type ChatNotificationTarget } from "$lib/chat/notifications/delivery";
import { attentionKey, type ChatAttentionSignal } from "$lib/chat/notifications/gate";
import { invitationProgress, openReceivedTransfers } from "$lib/components/invitations/inbox-model";
import { isolateText } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { SyncConflictLine } from "$lib/sync/status";

/** Where a notification comes from. The part of an unread key before its first colon names the same source. */
export const NOTIFICATION_SOURCES = [
  "invitation",
  "approval",
  "transfer",
  "contactRequest",
  "assignment",
  "message",
  "note",
  "conflict",
  "authority",
  "backup",
  "appUpdate",
] as const;

export type NotificationSource = (typeof NOTIFICATION_SOURCES)[number];

/** The place a notification opens. Each shell supplies the navigation. */
export type NotificationTarget =
  | { kind: "invitations"; invitationId: string | null }
  | { kind: "contacts" }
  | { kind: "chat"; target: ChatNotificationTarget }
  | { kind: "notes"; pageId: string; blockId: string | null }
  | { kind: "settings"; section: "data" | "about" };

/** One line of the notifications panel. */
export interface NotificationItem {
  /** Identifies the row while the panel updates. */
  key: string;
  source: NotificationSource;
  title: string;
  detail: string | null;
  /** When it happened, or null when the source records no time. */
  atMs: number | null;
  target: NotificationTarget;
  /** What reading the row marks as read. The row is unread while any of them is unread. */
  keys: readonly string[];
}

function timeOf(value: string): number | null {
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

function trimmedOrNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

/**
 * Lists the invitations, join approvals, and ownership offers that wait for this person. The keys are the ones the
 * invitations inbox counts, so seeing an item there reads it here too.
 *
 * @param t Translates catalog text.
 * @param data The loaded inbox lists.
 * @param nowMs The clock that decides which items expired.
 */
export function invitationItems(
  t: Translate,
  data: {
    invitations: readonly ReceivedInvitation[];
    approvals: readonly PendingApproval[];
    transfers: readonly TransferOffer[];
  },
  nowMs: number,
): NotificationItem[] {
  return [
    ...data.invitations
      .filter((invitation) => invitationProgress(invitation, nowMs).kind === "offered")
      .map((invitation): NotificationItem => {
        const key = `invitation:${invitation.id}`;
        return {
          key,
          source: "invitation",
          title: invitation.inviterName === null
            ? t("notifications.invitationUnknown")
            : t("notifications.invitation", isolateText(invitation.inviterName)),
          detail: trimmedOrNull(invitation.title),
          atMs: null,
          target: { kind: "invitations", invitationId: invitation.id },
          keys: [key],
        };
      }),
    ...data.approvals
      .filter((approval) => approval.state === "redeemed")
      .map((approval): NotificationItem => {
        const key = `approval:${approval.codeId}`;
        return {
          key,
          source: "approval",
          title: approval.redeemerName === null
            ? t("notifications.approvalUnknown")
            : t("notifications.approval", isolateText(approval.redeemerName)),
          detail: trimmedOrNull(approval.title),
          atMs: null,
          target: { kind: "invitations", invitationId: null },
          keys: [key],
        };
      }),
    ...openReceivedTransfers(data.transfers, nowMs).map((offer): NotificationItem => {
      const key = `transfer:${offer.offerId}`;
      return {
        key,
        source: "transfer",
        title: offer.otherName === null
          ? t("notifications.transferUnknown")
          : t("notifications.transfer", isolateText(offer.otherName)),
        detail: offer.title === null ? null : trimmedOrNull(offer.title),
        atMs: offer.offeredAt === null ? null : timeOf(offer.offeredAt),
        target: { kind: "invitations", invitationId: null },
        keys: [key],
      };
    }),
  ];
}

/** Lists the contact requests that wait for an answer. */
export function contactRequestItems(t: Translate, requests: readonly ContactRequest[]): NotificationItem[] {
  return requests.map((request) => {
    const key = `contactRequest:${request.id}`;
    return {
      key,
      source: "contactRequest",
      title: t("notifications.contactRequest", isolateText(request.displayName)),
      detail: null,
      atMs: timeOf(request.createdAt),
      target: { kind: "contacts" },
      keys: [key],
    };
  });
}

/** Lists the agent work that waits for this person. A new revision of the same work is unread again. */
export function assignmentItems(t: Translate, signals: readonly ChatAttentionSignal[]): NotificationItem[] {
  return signals.map((signal) => {
    const key = `assignment:${attentionKey(signal)}`;
    return {
      key,
      source: "assignment",
      title: t(`chat.notifications.titles.${signal.kind}`, isolateText(signal.agentName)),
      detail: t("chat.notifications.body", isolateText(signal.channelName)),
      atMs: timeOf(signal.updatedAt),
      target: {
        kind: "chat",
        target: {
          kind: "assignment",
          projectId: signal.projectId,
          channelId: signal.channelId,
          replyThreadId: signal.replyThreadId,
          assignmentId: signal.assignmentId,
        },
      },
      keys: [key],
    };
  });
}

/**
 * Lists the Chat messages written to this person, one row per conversation and kind so a talkative conversation
 * stays one line. The row shows and opens the newest message; a message without a project has no place to open.
 *
 * @param t Translates catalog text.
 * @param notices Unread messages, in any order.
 */
export function messageItems(t: Translate, notices: readonly ChatPersonalNotice[]): NotificationItem[] {
  const groups = new Map<string, ChatPersonalNotice[]>();
  for (const notice of notices) {
    if (notice.projectId === null) continue;
    const group = `${notice.kind}:${notice.conversationId}`;
    groups.set(group, [...(groups.get(group) ?? []), notice]);
  }
  return [...groups].flatMap(([group, members]) => {
    const [newest] = members.sort((left, right) => (timeOf(right.createdAt) ?? 0) - (timeOf(left.createdAt) ?? 0));
    if (!newest || newest.projectId === null) return [];
    const author = newest.authorName ?? t("chat.timeline.unknownAuthor");
    return [{
      key: `message:${group}`,
      source: "message",
      title: newest.kind === "mention" && newest.channelName !== null
        ? t("chat.notifications.mentionTitle", isolateText(author), isolateText(newest.channelName))
        : t("chat.notifications.directTitle", isolateText(author)),
      detail: trimmedOrNull(newest.preview),
      atMs: timeOf(newest.createdAt),
      target: {
        kind: "chat",
        target: {
          kind: "message",
          projectId: newest.projectId,
          conversationId: newest.conversationId,
          channelId: newest.channelId,
          replyThreadId: newest.channelId === null ? null : newest.replyThreadId,
          itemId: newest.itemId,
          title: newest.channelId === null ? fitTargetTitle(author) : null,
        },
      },
      keys: members.map((notice) => `message:${notice.itemId}`),
    } satisfies NotificationItem];
  });
}

/**
 * Lists the Notes pages where another person mentioned this one.
 *
 * @param t Translates catalog text.
 * @param mentions Recent mentions.
 * @param authorName Resolves a person id to a name this device knows.
 */
export function noteMentionItems(
  t: Translate,
  mentions: readonly RecentNotesMention[],
  authorName: (personId: string) => string | null,
): NotificationItem[] {
  return mentions.map((mention) => {
    const key = `note:${mention.id}`;
    const author = mention.authorPersonId === null ? null : authorName(mention.authorPersonId);
    return {
      key,
      source: "note",
      title: author === null
        ? t("notifications.noteMentionUnknown")
        : t("notifications.noteMention", isolateText(author)),
      detail: trimmedOrNull(mention.pageTitle) ?? t("notes.untitled"),
      atMs: timeOf(mention.createdTime),
      target: { kind: "notes", pageId: mention.pageId, blockId: mention.blockId },
      keys: [key],
    };
  });
}

/** Lists what two devices changed at once and nobody settled yet, one row per kind of data. */
export function conflictItems(t: Translate, lines: readonly SyncConflictLine[]): NotificationItem[] {
  return lines.map(({ table, line }) => {
    const key = `conflict:${table}`;
    return {
      key,
      source: "conflict",
      title: t("notifications.syncConflicts"),
      detail: line,
      atMs: null,
      target: { kind: "settings", section: "data" },
      keys: [key],
    };
  });
}

/** Lists the vault decisions that wait for this person: an unsaved recovery kit, contests, and late changes. */
export function authorityItems(
  t: Translate,
  state: {
    kitPending: boolean;
    contests: readonly Pick<SyncContest, "rootHash">[];
    lateChanges: readonly SyncLateChange[];
    lateTotal: number;
  },
): NotificationItem[] {
  const target: NotificationTarget = { kind: "settings", section: "data" };
  const items: NotificationItem[] = [];
  if (state.kitPending) {
    const key = "authority:kit";
    items.push({ key, source: "authority", title: t("notifications.recoveryKit"), detail: null, atMs: null, target, keys: [key] });
  }
  for (const contest of state.contests) {
    const key = `authority:contest:${contest.rootHash}`;
    items.push({ key, source: "authority", title: t("notifications.contest"), detail: null, atMs: null, target, keys: [key] });
  }
  if (state.lateTotal > 0) {
    const times = state.lateChanges.flatMap((change) => (change.changedAtMs === null ? [] : [change.changedAtMs]));
    items.push({
      key: "authority:late",
      source: "authority",
      title: t("notifications.lateChanges", state.lateTotal),
      detail: null,
      atMs: times.length === 0 ? null : Math.max(...times),
      target,
      // One more change is worth another look; deciding one is not.
      keys: lateChangeKeys(state.lateChanges),
    });
  }
  return items;
}

function lateChangeKeys(changes: readonly SyncLateChange[]): string[] {
  return changes.length === 0
    ? ["authority:late"]
    : changes.map((change) => fitKey(`authority:late:${change.removalRevision}:${change.table}:${change.rowKey}`));
}

/** Reports that automatic backups stopped working; the same reason stays one row until a backup succeeds. */
export function backupItems(
  t: Translate,
  failure: { kind: AutomaticBackupFailureKind; at: string } | null,
): NotificationItem[] {
  if (failure === null) return [];
  const key = `backup:${failure.kind}`;
  return [{
    key,
    source: "backup",
    title: t("notifications.backupFailed"),
    detail: t(`notifications.backupReason.${failure.kind}`),
    atMs: timeOf(failure.at),
    target: { kind: "settings", section: "data" },
    keys: [key],
  }];
}

/** Reports a release newer than this build. */
export function appUpdateItems(t: Translate, version: string | null): NotificationItem[] {
  if (version === null) return [];
  const key = `appUpdate:${version}`;
  return [{
    key,
    source: "appUpdate",
    title: t("notifications.appUpdate"),
    detail: version,
    atMs: null,
    target: { kind: "settings", section: "about" },
    keys: [key],
  }];
}

/** Longest key kept as read. Keys hold an id, a hash, or a synced row key. */
export const MAX_NOTIFICATION_KEY_LENGTH = 160;

/** Cuts a key built from a synced row key, which another device chose, to the length that can be stored. */
function fitKey(key: string): string {
  return key.slice(0, MAX_NOTIFICATION_KEY_LENGTH);
}

/** Whether something in this row was not read yet. */
export function isUnread(item: Pick<NotificationItem, "keys">, read: ReadonlySet<string>): boolean {
  return item.keys.some((key) => !read.has(key));
}

/**
 * Orders the panel: unread first, and the newest first within each half. A row without a time waits for an answer
 * instead of reporting a moment, so it leads its half.
 */
export function orderNotifications(
  items: readonly NotificationItem[],
  read: ReadonlySet<string>,
): NotificationItem[] {
  return items
    .map((item, index) => ({ item, index, unread: isUnread(item, read) }))
    .sort((left, right) => {
      if (left.unread !== right.unread) return left.unread ? -1 : 1;
      const leftAt = left.item.atMs ?? Number.POSITIVE_INFINITY;
      const rightAt = right.item.atMs ?? Number.POSITIVE_INFINITY;
      return leftAt === rightAt ? left.index - right.index : rightAt > leftAt ? 1 : -1;
    })
    .map(({ item }) => item);
}
