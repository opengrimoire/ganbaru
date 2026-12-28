import type { AutomaticBackupFailureKind } from "$lib/vault/automatic-backup";
import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import type {
  PendingApproval,
  ReceivedInvitation,
  SharedItemProject,
  SharedScopeKind,
  TransferOffer,
} from "$lib/api/collaboration";
import type { ContactRequest } from "$lib/api/contacts";
import type { RecentNotesMention } from "$lib/api/notes/collaboration";
import type { SyncContest, SyncLateChange } from "$lib/api/sync";
import type { EventColor } from "$lib/calendar/types";
import { fitTargetTitle, type ChatNotificationTarget } from "$lib/chat/notifications/delivery";
import { attentionKey, type ChatAttentionSignal } from "$lib/chat/notifications/gate";
import { invitationProgress, openReceivedTransfers } from "$lib/components/invitations/inbox-model";
import { isolateText } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import { syncDeviceGivenName, type SyncConflictLine } from "$lib/sync/status";
import type { WithdrawnAgent } from "$lib/chat/agents/agent-model";
import type { ChatParticipantId, ChatProjectPictureRead } from "$lib/chat/contracts";
import type { PictureIcon } from "$lib/profile/picture-icon";
import { projectIconFromRow, projectImageFromRow } from "$lib/projects/image";
import type { ProjectImage } from "$lib/projects/types";

/** Where a notification comes from. The part of an unread key before its first colon names the same source. */
export const NOTIFICATION_SOURCES = [
  "invitation",
  "approval",
  "transfer",
  "contactRequest",
  "assignment",
  "agentModel",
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
  | { kind: "appUpdate" }
  | { kind: "chat"; target: ChatNotificationTarget }
  | { kind: "notes"; pageId: string; blockId: string | null }
  | { kind: "settings"; section: "data" | "about" | "agents" };

/** The person a notification is about, drawn as their avatar. */
export interface NotificationPerson {
  /** Their person key, null when the source does not know it. */
  key: string | null;
  name: string;
  /** The palette slot their own card chose, null to use their contact card or a color from their key. */
  color: EventColor | null;
}

/** The project a notification happens in, drawn as its avatar. */
export interface NotificationProject {
  name: string;
  color: EventColor | null;
  image: ProjectImage | undefined;
  icon: PictureIcon | undefined;
}

/** The Chat agent a notification is about, drawn as the agent's own avatar. */
export interface NotificationAgent {
  name: string;
  /** The provider icon family of its model's company, null while this device does not know the agent. */
  iconFamilyId: string | null;
}

/** One line of the notifications panel. */
export interface NotificationItem {
  /** Identifies the row while the panel updates. */
  key: string;
  source: NotificationSource;
  title: string;
  /** A short second line that says what or where, shown on every row. */
  detail: string;
  /** Who it is about, or null when no one in particular. */
  person: NotificationPerson | null;
  /** The Chat agent it is about, or null when it is about no agent. */
  agent: NotificationAgent | null;
  /** The project it happens in, drawn as the badge on the avatar of its person or agent; null when unknown here. */
  project: NotificationProject | null;
  /** When it happened, or null for a standing condition that has no moment. */
  atMs: number | null;
  target: NotificationTarget;
  /** What reading the row marks as read. The row is unread while any of them is unread. */
  keys: readonly string[];
}

/**
 * The project `name` as its avatar draws it from the picture a native read sent.
 *
 * @param name The project name.
 * @param picture The project's color, icon, and image columns.
 */
export function notificationProject(name: string, picture: ChatProjectPictureRead): NotificationProject {
  return {
    name,
    color: picture.color,
    image: picture.image === null ? undefined : projectImageFromRow({
      image_path: picture.image.path,
      image_center_x: picture.image.centerX,
      image_center_y: picture.image.centerY,
      image_zoom: picture.image.zoom,
      image_enabled: picture.image.shown ? 1 : 0,
    }),
    icon: projectIconFromRow({ icon_name: picture.iconName, icon_enabled: picture.iconShown ? 1 : 0 }),
  };
}

/** `place` followed by the name of its project in parentheses, or `place` alone without a project. */
function inProject(t: Translate, place: string, projectName: string | null | undefined): string {
  const project = trimmedOrNull(projectName ?? null);
  return project === null ? place : t("notifications.inProject", place, isolateText(project));
}

function timeOf(value: string): number | null {
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

function trimmedOrNull(value: string | null | undefined): string | null {
  const trimmed = value?.trim() ?? "";
  return trimmed === "" ? null : trimmed;
}

function timeOrNull(value: string | null | undefined): number | null {
  return value === null || value === undefined ? null : timeOf(value);
}

function person(key: string | null, name: string | null, color: EventColor | null = null): NotificationPerson | null {
  return name === null ? null : { key, name, color };
}

/**
 * What a shared item is called: its title, else the kind of thing it is, followed by its project when the item is
 * inside one. A shared project is named once.
 */
function sharedItemDetail(
  t: Translate,
  title: string | null,
  scopeKind: SharedScopeKind | null,
  project: SharedItemProject | null = null,
): string {
  const item = trimmedOrNull(title)
    ?? (scopeKind === null ? t("notifications.sharedItem") : t(`collaboration.inbox.scopeKind.${scopeKind}`));
  return scopeKind === "project" ? item : inProject(t, item, project?.name);
}

/** The project a shared item belongs to on this device, as its row draws it. */
function sharedItemProject(project: SharedItemProject | null): NotificationProject | null {
  return project === null ? null : notificationProject(project.name, project.picture);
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
          detail: sharedItemDetail(t, invitation.title, invitation.scopeKind),
          person: person(invitation.inviterKey, invitation.inviterName),
          agent: null,
          project: null,
          atMs: timeOrNull(invitation.createdAt),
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
          detail: sharedItemDetail(t, approval.title, approval.scopeKind, approval.project ?? null),
          person: person(approval.redeemerKey, approval.redeemerName),
          agent: null,
          project: sharedItemProject(approval.project ?? null),
          atMs: timeOrNull(approval.redeemedAt),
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
        detail: sharedItemDetail(t, offer.title, offer.scopeKind, offer.project ?? null),
        person: person(offer.direction === "received" ? offer.ownerKey : offer.candidateKey, offer.otherName),
        agent: null,
        project: sharedItemProject(offer.project ?? null),
        atMs: timeOrNull(offer.offeredAt),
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
      detail: trimmedOrNull(request.fullName) ?? t("notifications.contactRequestDetail"),
      person: { key: request.publicKey, name: request.displayName, color: request.color },
      agent: null,
      project: null,
      atMs: timeOf(request.createdAt),
      target: { kind: "contacts" },
      keys: [key],
    };
  });
}

/**
 * Lists the agent work that waits for this person. A new revision of the same work is unread again.
 *
 * @param t Translates catalog text.
 * @param signals The work that waits, in any order.
 * @param agentIconOf The provider icon family of an agent's avatar, null when this device does not know the agent.
 */
export function assignmentItems(
  t: Translate,
  signals: readonly ChatAttentionSignal[],
  agentIconOf: (agentParticipantId: string) => string | null = () => null,
): NotificationItem[] {
  return signals.map((signal) => {
    const key = `assignment:${attentionKey(signal)}`;
    return {
      key,
      source: "assignment",
      title: t(`chat.notifications.titles.${signal.kind}`, isolateText(signal.agentName)),
      detail: assignmentDetail(t, signal),
      person: null,
      agent: {
        name: signal.agentName,
        iconFamilyId: agentIconOf(signal.agentParticipantId),
      },
      project: notificationProject(signal.projectName, signal.projectPicture),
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

/** The key of the row that says the model of an agent is gone. */
export function agentModelKey(agentId: ChatParticipantId): string {
  return fitKey(`agentModel:${agentId}`);
}

/** Reports the agents of the person's channels whose provider stopped offering their model. */
export function agentModelItems(t: Translate, agents: readonly WithdrawnAgent[]): NotificationItem[] {
  return agents.map(({ agentId, name, iconFamilyId }) => {
    const key = agentModelKey(agentId);
    return {
      key,
      source: "agentModel",
      title: t("notifications.agentModel", isolateText(name)),
      detail: t("notifications.agentModelDetail"),
      person: null,
      agent: { name, iconFamilyId },
      project: null,
      atMs: null,
      target: { kind: "settings", section: "agents" },
      keys: [key],
    };
  });
}

/** Where the agent's work is, with the state reason after it when there is one. */
function assignmentDetail(t: Translate, signal: ChatAttentionSignal): string {
  const place = inProject(t, t("chat.notifications.body", isolateText(signal.channelName)), signal.projectName);
  const reason = trimmedOrNull(signal.stateReason);
  return reason === null ? place : t("notifications.withReason", place, reason);
}

/**
 * The title of a conversation's row: the newest message's author alone, or with how many messages wait when there are
 * several. Several authors are counted without a name. Only a fully loaded group names one author, since the
 * messages a read only counted may have others.
 */
function messageRowTitle(
  t: Translate,
  newest: ChatPersonalNotice,
  members: readonly ChatPersonalNotice[],
): string {
  const author = isolateText(newest.authorName ?? t("chat.timeline.unknownAuthor"));
  const channel = newest.kind === "mention" && newest.channelName !== null ? isolateText(newest.channelName) : null;
  const total = Math.max(members.length, ...members.map((member) => member.unreadCount));
  if (total === 1) {
    return channel === null
      ? t("chat.notifications.directTitle", author)
      : t("chat.notifications.mentionTitle", author, channel);
  }
  const count = String(total);
  const oneAuthor = total === members.length && members.every((member) => member.authorKey === newest.authorKey && member.authorName === newest.authorName);
  if (channel === null) {
    return oneAuthor
      ? t("notifications.messages.directFrom", author, count)
      : t("notifications.messages.direct", count);
  }
  return oneAuthor
    ? t("notifications.messages.mentionFrom", author, count, channel)
    : t("notifications.messages.mention", count, channel);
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
      title: inProject(
        t,
        messageRowTitle(t, newest, members),
        newest.projectName,
      ),
      detail: trimmedOrNull(newest.preview) ?? t("chat.notifications.messageBody"),
      person: person(newest.authorKey ?? null, newest.authorName),
      agent: null,
      project: !newest.projectName || !newest.projectPicture
        ? null
        : notificationProject(newest.projectName, newest.projectPicture),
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
 * Lists the Notes pages where another person mentioned this one, naming each author as a contact or a member of a
 * shared space.
 *
 * @param t Translates catalog text.
 * @param mentions Recent mentions.
 */
export function noteMentionItems(t: Translate, mentions: readonly RecentNotesMention[]): NotificationItem[] {
  return mentions.map((mention) => {
    const key = `note:${mention.id}`;
    const author = person(mention.authorKey, trimmedOrNull(mention.authorName));
    return {
      key,
      source: "note",
      title: author === null
        ? t("notifications.noteMentionUnknown")
        : t("notifications.noteMention", isolateText(author.name)),
      detail: inProject(t, trimmedOrNull(mention.pageTitle) ?? t("notes.untitled"), mention.projectName),
      person: author,
      agent: null,
      project: mention.projectName === null || mention.projectPicture === null
        ? null
        : notificationProject(mention.projectName, mention.projectPicture),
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
      person: null,
      agent: null,
      project: null,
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
    items.push({
      key,
      source: "authority",
      title: t("notifications.recoveryKit"),
      detail: t("notifications.recoveryKitDetail"),
      person: null,
      agent: null,
      project: null,
      atMs: null,
      target,
      keys: [key],
    });
  }
  for (const contest of state.contests) {
    const key = `authority:contest:${contest.rootHash}`;
    items.push({
      key,
      source: "authority",
      title: t("notifications.contest"),
      detail: t("notifications.contestDetail"),
      person: null,
      agent: null,
      project: null,
      atMs: null,
      target,
      keys: [key],
    });
  }
  if (state.lateTotal > 0) {
    const times = state.lateChanges.flatMap((change) => (change.changedAtMs === null ? [] : [change.changedAtMs]));
    items.push({
      key: "authority:late",
      source: "authority",
      title: t("notifications.lateChanges", state.lateTotal),
      detail: lateChangesDetail(t, state.lateChanges, state.lateTotal),
      person: null,
      agent: null,
      project: null,
      atMs: times.length === 0 ? null : Math.max(...times),
      target,
      // One more change is worth another look; deciding one is not.
      keys: lateChangeKeys(state.lateChanges),
    });
  }
  return items;
}

/** Names the removed device the late changes came from when there is one, so the row says whose they are. */
function lateChangesDetail(t: Translate, changes: readonly SyncLateChange[], total: number): string {
  const devices = new Set(changes.map((change) => change.device.deviceId));
  const [first] = changes;
  const name = devices.size === 1 && first !== undefined && changes.length === total ? syncDeviceGivenName(first.device) : null;
  return name === null ? t("notifications.lateChangesFromRemoved") : t("notifications.lateChangesFrom", isolateText(name));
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
    person: null,
    agent: null,
    project: null,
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
    detail: t("notifications.appUpdateDetail", version),
    person: null,
    agent: null,
    project: null,
    atMs: null,
    target: { kind: "appUpdate" },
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
