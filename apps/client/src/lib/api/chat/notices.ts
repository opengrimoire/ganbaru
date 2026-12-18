import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import {
  readEnum,
  readIdentifier,
  readNullable,
  readRecord,
  readString,
  readUtcTimestamp,
} from "$lib/chat/validation/readers";
import type { ChatProjectPictureRead } from "$lib/chat/contracts";
import { parseProjectPicture } from "$lib/chat/validation/project-picture";

const NOTICE_KINDS = ["mention", "direct"] as const;
/** Longest name or preview a notice may carry, in characters, so a hostile row cannot flood a notification. */
const MAX_NOTICE_TEXT_CHARS = 256;

/** Why a message is a notice: it mentions the reader, or it was written to them in a direct conversation. */
export type ChatPersonalNoticeKind = (typeof NOTICE_KINDS)[number];

/** One recent unread message for this device's person, drawn from a shared space and named by its verified author. */
export interface ChatPersonalNotice {
  itemId: string;
  conversationId: string;
  kind: ChatPersonalNoticeKind;
  projectId: string | null;
  /** The name of the conversation's project, null without one or from a native build that sends none. */
  projectName?: string | null;
  /** What the conversation's project draws as its avatar, null without one or from a native build that sends none. */
  projectPicture?: ChatProjectPictureRead | null;
  /** The verified author's person key, null when the author has none. */
  authorKey?: string | null;
  /** The channel, null in a direct conversation. */
  channelId: string | null;
  channelName: string | null;
  /** The reply thread, null for a root message. */
  replyThreadId: string | null;
  /** The verified author's name, null when this device does not know it. */
  authorName: string | null;
  /** The start of the message text, shown only when the device allows content in notifications. */
  preview: string;
  createdAt: string;
  /** How many unread notices share its conversation and kind, this one included, counting those the read did not load. */
  unreadCount: number;
}

function readBoundedText(value: unknown, label: string): string {
  const text = readString(value, label);
  if ([...text].length > MAX_NOTICE_TEXT_CHARS) throw new Error(`${label} exceeds ${MAX_NOTICE_TEXT_CHARS} characters`);
  return text;
}

/** Reads a count of unread notices, which always includes the notice that carries it. */
function readUnreadCount(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) throw new Error(`${label} must be a positive integer`);
  return value;
}

function readNotice(value: unknown, label: string): ChatPersonalNotice {
  const record = readRecord(value, label);
  const kind = readEnum(record.kind, NOTICE_KINDS, `${label}.kind`);
  const channelId = readNullable(record.channelId, `${label}.channelId`, readIdentifier);
  const replyThreadId = readNullable(record.replyThreadId, `${label}.replyThreadId`, readIdentifier);
  if (replyThreadId !== null && channelId === null) throw new Error(`${label}.replyThreadId needs a channel`);
  return {
    itemId: readIdentifier(record.itemId, `${label}.itemId`),
    conversationId: readIdentifier(record.conversationId, `${label}.conversationId`),
    kind,
    projectId: readNullable(record.projectId, `${label}.projectId`, readIdentifier),
    projectName: record.projectName === undefined ? null : readNullable(record.projectName, `${label}.projectName`, readBoundedText),
    projectPicture: record.projectPicture === undefined || record.projectPicture === null
      ? null
      : parseProjectPicture(record.projectPicture, `${label}.projectPicture`),
    channelId,
    channelName: readNullable(record.channelName, `${label}.channelName`, readBoundedText),
    replyThreadId,
    authorName: readNullable(record.authorName, `${label}.authorName`, readBoundedText),
    authorKey: record.authorKey === undefined ? null : readNullable(record.authorKey, `${label}.authorKey`, readBoundedText),
    preview: readBoundedText(record.preview, `${label}.preview`),
    createdAt: readUtcTimestamp(record.createdAt, `${label}.createdAt`),
    unreadCount: readUnreadCount(record.unreadCount, `${label}.unreadCount`),
  };
}

/**
 * Validates the result of `chat_list_personal_notices`. A malformed entry is logged and dropped, so one hostile
 * message cannot silence every other notice.
 *
 * @param value The untrusted command result.
 * @throws When the result is not a list.
 */
export function parseChatPersonalNotices(value: unknown): ChatPersonalNotice[] {
  if (!Array.isArray(value)) throw new Error("Chat personal notices must be an array");
  return value.flatMap((entry: unknown, index) => {
    try {
      return [readNotice(entry, `Chat personal notices[${index}]`)];
    } catch (cause: unknown) {
      console.warn("Dropped a malformed Chat personal notice", cause);
      return [];
    }
  });
}

/**
 * Reads the recent unread messages that mention this device's person or were written to them in a direct
 * conversation, newest first.
 */
export async function listChatPersonalNotices(): Promise<ChatPersonalNotice[]> {
  return parseChatPersonalNotices(await invoke<unknown>("chat_list_personal_notices", { dbUrl: await ensureDbUrl() }));
}
