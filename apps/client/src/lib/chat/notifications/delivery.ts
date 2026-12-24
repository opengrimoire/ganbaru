import type { ChatChannelId, ChatReplyThreadId, ChatWorkAssignmentId } from "$lib/chat/contracts";
import { readEnum, readIdentifier, readNullable, readRecord, readString } from "$lib/chat/validation/readers";
import type { ChatAttentionKind, ChatAttentionSignal, ChatNotificationDelivery } from "./gate";

const CHAT_NOTIFICATION_TARGET_KINDS = ["assignment", "notifications", "message"] as const;
/** Longest direct conversation title a message target carries, in bytes, as the native side bounds it. */
export const MAX_TARGET_TITLE_BYTES = 256;

/**
 * Cuts a direct conversation title to the bytes a message target may carry, never splitting a character.
 *
 * @param title The title to fit.
 */
export function fitTargetTitle(title: string): string {
  const encoder = new TextEncoder();
  if (encoder.encode(title).byteLength <= MAX_TARGET_TITLE_BYTES) return title;
  let bytes = 0;
  let fitted = "";
  for (const character of title) {
    bytes += encoder.encode(character).byteLength;
    if (bytes > MAX_TARGET_TITLE_BYTES) break;
    fitted += character;
  }
  return fitted;
}
const SUMMARY_KIND_ORDER: readonly ChatAttentionKind[] = ["answer", "approval", "review", "failure"];

/** Where an opened Chat notification leads, as `show_chat_notification` takes it and `chat-notification-open` returns it. */
export type ChatNotificationTarget =
  | {
    kind: "assignment";
    projectId: string;
    channelId: ChatChannelId;
    replyThreadId: ChatReplyThreadId;
    assignmentId: ChatWorkAssignmentId;
  }
  | { kind: "notifications" }
  | {
    kind: "message";
    projectId: string;
    conversationId: string;
    /** The channel, null for a direct conversation. */
    channelId: ChatChannelId | null;
    /** The reply thread, which only a channel has. */
    replyThreadId: ChatReplyThreadId | null;
    itemId: string;
    /** The name that titles a direct conversation until its pane reads it, null for a channel. */
    title: string | null;
  };

/** The localized text and target of one system notification. */
export interface ChatNotificationText {
  title: string;
  body: string;
  openLabel: string;
  target: ChatNotificationTarget;
}

/** Catalog text the notification builder needs, injected so the builder stays pure. */
export interface ChatNotificationLabels {
  title(kind: ChatAttentionKind, agent: string): string;
  body(channel: string): string;
  bodyWithReason(channel: string, reason: string): string;
  summaryTitle(count: number): string;
  summaryCount(kind: ChatAttentionKind, count: number): string;
  list(values: string[]): string;
  openThread: string;
  openList: string;
}

function singleBody(signal: ChatAttentionSignal, includeContent: boolean, labels: ChatNotificationLabels): string {
  const reason = signal.stateReason?.trim();
  return includeContent && signal.kind === "failure" && reason
    ? labels.bodyWithReason(signal.channelName, reason)
    : labels.body(signal.channelName);
}

/**
 * Builds the text of a gate delivery. A single notification names the agent, kind, and channel and opens its
 * reply thread; a summary counts each kind and opens the review queue. Content beyond names appears only when the
 * device allows it, and then only as the failure reason.
 *
 * @param delivery What the gate released.
 * @param includeContent The device preference that allows failure reasons in notification text.
 * @param labels Localized catalog text.
 */
export function chatNotificationText(
  delivery: ChatNotificationDelivery,
  includeContent: boolean,
  labels: ChatNotificationLabels,
): ChatNotificationText {
  if (delivery.kind === "single") {
    const { signal } = delivery;
    return {
      title: labels.title(signal.kind, signal.agentName),
      body: singleBody(signal, includeContent, labels),
      openLabel: labels.openThread,
      target: {
        kind: "assignment",
        projectId: signal.projectId,
        channelId: signal.channelId,
        replyThreadId: signal.replyThreadId,
        assignmentId: signal.assignmentId,
      },
    };
  }
  const parts = SUMMARY_KIND_ORDER
    .filter((kind) => delivery.counts[kind] > 0)
    .map((kind) => labels.summaryCount(kind, delivery.counts[kind]));
  return {
    title: labels.summaryTitle(delivery.signals.length),
    body: labels.list(parts),
    openLabel: labels.openList,
    target: { kind: "notifications" },
  };
}

function readTargetTitle(value: unknown, label: string): string {
  const title = readString(value, label);
  if (new TextEncoder().encode(title).byteLength > MAX_TARGET_TITLE_BYTES) {
    throw new Error(`${label} exceeds the ${MAX_TARGET_TITLE_BYTES} byte limit`);
  }
  return title;
}

function parseMessageTarget(record: Record<string, unknown>, label: string): ChatNotificationTarget {
  const channelId = readNullable(record.channelId, `${label}.channelId`, readIdentifier);
  const replyThreadId = readNullable(record.replyThreadId, `${label}.replyThreadId`, readIdentifier);
  if (replyThreadId !== null && channelId === null) throw new Error(`${label}.replyThreadId needs a channel`);
  return {
    kind: "message",
    projectId: readIdentifier(record.projectId, `${label}.projectId`),
    conversationId: readIdentifier(record.conversationId, `${label}.conversationId`),
    channelId,
    replyThreadId,
    itemId: readIdentifier(record.itemId, `${label}.itemId`),
    title: readNullable(record.title, `${label}.title`, readTargetTitle),
  };
}

/**
 * Validates the payload of `chat-notification-open`.
 *
 * @param value The untrusted event payload.
 */
export function parseChatNotificationTarget(value: unknown, label = "Chat notification target"): ChatNotificationTarget {
  const record = readRecord(value, label);
  const kind = readEnum(record.kind, CHAT_NOTIFICATION_TARGET_KINDS, `${label}.kind`);
  if (kind === "notifications") return { kind };
  if (kind === "message") return parseMessageTarget(record, label);
  return {
    kind,
    projectId: readIdentifier(record.projectId, `${label}.projectId`),
    channelId: readIdentifier(record.channelId, `${label}.channelId`),
    replyThreadId: readIdentifier(record.replyThreadId, `${label}.replyThreadId`),
    assignmentId: readIdentifier(record.assignmentId, `${label}.assignmentId`),
  };
}
