import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import type { ChatProjectPictureRead } from "$lib/chat/contracts";
import { readBoolean, readNonNegativeSafeInteger, readNullable, readRecord, readString } from "$lib/utils/readers";
import { invalidateNotesNotificationSchedule } from "$lib/notes/collaboration/notification-schedule.svelte";
import {
  mapNotesCommentThreadDto,
  mapNotesLocalUserDto,
  mapNotesMentionNotificationDto,
  mapNotesPageNotificationSettingsDto,
  mapNotesSuggestionDto,
} from "$lib/notes/validation/response-mappers";
import type {
  NotesCommentCreate,
  NotesCommentThread,
  NotesCommentThreadReadUpdate,
  NotesCommentUpdate,
  NotesLocalUser,
  NotesMentionNotification,
  NotesMentionNotificationDeliveryUpdate,
  NotesPageNotificationLevel,
  NotesPageNotificationSettings,
  NotesSuggestion,
  NotesSuggestionCreate,
} from "$lib/notes/types";
import { invokeNotesMutation } from "./mutation";

export async function getNotesLocalUser(): Promise<NotesLocalUser> {
  const dbUrl = await ensureDbUrl();
  return mapNotesLocalUserDto(await invoke<unknown>("notes_local_user", { dbUrl }));
}

export async function listPendingNotesMentionNotifications():
  Promise<NotesMentionNotification[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await invoke<unknown>("notes_list_pending_mention_notifications", { dbUrl });
  if (!Array.isArray(rows)) {
    throw new Error("notes_list_pending_mention_notifications returned a non-array payload");
  }
  return rows.map(mapNotesMentionNotificationDto);
}

/** One recent mention of this person, written by someone else in a shared page. */
export interface RecentNotesMention {
  id: string;
  pageId: string;
  pageTitle: string;
  /** The name of the page's project, null for a page outside every project. */
  projectName: string | null;
  /** What the page's project draws as its avatar, null for a page outside every project or from a build that sends none. */
  projectPicture: ChatProjectPictureRead | null;
  blockId: string | null;
  /** The person who wrote it, null when unknown. */
  authorPersonId: string | null;
  /** The author's person key, null from a build that sends none. */
  authorKey: string | null;
  /** The name this device knows the author by, as a contact or a member of a shared space; null when it knows none. */
  authorName: string | null;
  createdTime: string;
}

/** Reads the picture a Notes read sends in snake case into the shape Chat reads use. */
function readNotesProjectPicture(value: unknown): ChatProjectPictureRead | null {
  if (value === undefined || value === null) return null;
  const label = "recent mention.project_picture";
  const record = readRecord(value, label);
  return {
    color: readNullable(record.color, `${label}.color`, readNonNegativeSafeInteger),
    iconName: readNullable(record.icon_name, `${label}.icon_name`, readString),
    iconShown: readBoolean(record.icon_shown, `${label}.icon_shown`),
    image: readNullable(record.image, `${label}.image`, (image, imageLabel) => {
      const fields = readRecord(image, imageLabel);
      return {
        path: readString(fields.path, `${imageLabel}.path`),
        centerX: readNonNegativeSafeInteger(fields.center_x, `${imageLabel}.center_x`),
        centerY: readNonNegativeSafeInteger(fields.center_y, `${imageLabel}.center_y`),
        zoom: readNonNegativeSafeInteger(fields.zoom, `${imageLabel}.zoom`),
        shown: readBoolean(fields.shown, `${imageLabel}.shown`),
      };
    }),
  };
}

function parseRecentNotesMention(value: unknown): RecentNotesMention {
  const mention = mapNotesMentionNotificationDto(value);
  const author = (value as { author_person_id?: unknown }).author_person_id ?? null;
  if (author !== null && typeof author !== "string") throw new Error("recent mention.author_person_id must be a string");
  const projectName = (value as { project_name?: unknown }).project_name ?? null;
  if (projectName !== null && typeof projectName !== "string") throw new Error("recent mention.project_name must be a string");
  return {
    id: mention.id,
    pageId: mention.page_id,
    pageTitle: mention.page_title,
    projectName,
    projectPicture: readNotesProjectPicture((value as { project_picture?: unknown }).project_picture),
    blockId: mention.block_id,
    authorPersonId: author,
    authorKey: readNullable((value as { author_key?: unknown }).author_key ?? null, "recent mention.author_key", readString),
    authorName: readNullable((value as { author_name?: unknown }).author_name ?? null, "recent mention.author_name", readString),
    createdTime: mention.created_time,
  };
}

/** Lists the mentions of this person that other people wrote in the last week, newest first. */
export async function listRecentNotesMentions(): Promise<RecentNotesMention[]> {
  const rows = await invoke<unknown>("notes_list_recent_mentions", { dbUrl: await ensureDbUrl() });
  if (!Array.isArray(rows)) throw new Error("notes_list_recent_mentions returned a non-array payload");
  return rows.map(parseRecentNotesMention);
}

export async function markNotesMentionNotificationsDelivered(
  request: NotesMentionNotificationDeliveryUpdate,
): Promise<NotesMentionNotification[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await invoke<unknown>("notes_mark_mention_notifications_delivered", {
    dbUrl,
    request,
  });
  if (!Array.isArray(rows)) {
    throw new Error("notes_mark_mention_notifications_delivered returned a non-array payload");
  }
  return rows.map(mapNotesMentionNotificationDto);
}

export async function listNotesComments(
  pageId: string,
  includeResolved = false,
  blockIds?: readonly string[],
): Promise<NotesCommentThread[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await invoke<unknown>("notes_list_comments", {
    dbUrl,
    pageId,
    includeResolved,
    blockIds: blockIds ? [...blockIds] : null,
  });
  if (!Array.isArray(rows)) throw new Error("notes_list_comments returned a non-array payload");
  return rows.map(mapNotesCommentThreadDto);
}

export async function markNotesCommentThreadsRead(
  request: NotesCommentThreadReadUpdate,
): Promise<NotesCommentThread[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await invoke<unknown>("notes_mark_comment_threads_read", { dbUrl, request });
  if (!Array.isArray(rows)) {
    throw new Error("notes_mark_comment_threads_read returned a non-array payload");
  }
  return rows.map(mapNotesCommentThreadDto);
}

export async function createNotesComment(
  request: NotesCommentCreate,
): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  const thread = mapNotesCommentThreadDto(
    await invokeNotesMutation("notes_create_comment", { dbUrl, request }),
  );
  invalidateNotesNotificationSchedule();
  return thread;
}

export async function updateNotesComment(
  commentId: string,
  update: NotesCommentUpdate,
): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  const thread = mapNotesCommentThreadDto(
    await invokeNotesMutation("notes_update_comment", { dbUrl, commentId, update }),
  );
  invalidateNotesNotificationSchedule();
  return thread;
}

export async function deleteNotesComment(commentId: string): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  const thread = mapNotesCommentThreadDto(
    await invokeNotesMutation("notes_delete_comment", { dbUrl, commentId }),
  );
  invalidateNotesNotificationSchedule();
  return thread;
}

export async function resolveNotesCommentThread(
  discussionId: string,
  resolved = true,
): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  const thread = mapNotesCommentThreadDto(
    await invokeNotesMutation("notes_resolve_comment_thread", { dbUrl, discussionId, resolved }),
  );
  invalidateNotesNotificationSchedule();
  return thread;
}

export async function listNotesSuggestions(
  pageId: string,
  includeDecided = false,
): Promise<NotesSuggestion[]> {
  const dbUrl = await ensureDbUrl();
  const rows = await invoke<unknown>("notes_list_suggestions", { dbUrl, pageId, includeDecided });
  if (!Array.isArray(rows)) throw new Error("notes_list_suggestions returned a non-array payload");
  return rows.map(mapNotesSuggestionDto);
}

export async function createNotesSuggestion(
  request: NotesSuggestionCreate,
): Promise<NotesSuggestion> {
  const dbUrl = await ensureDbUrl();
  return mapNotesSuggestionDto(
    await invokeNotesMutation("notes_create_suggestion", { dbUrl, request }),
  );
}

export async function acceptNotesSuggestion(suggestionId: string): Promise<NotesSuggestion> {
  const dbUrl = await ensureDbUrl();
  return mapNotesSuggestionDto(
    await invokeNotesMutation("notes_accept_suggestion", { dbUrl, suggestionId }),
  );
}

export async function rejectNotesSuggestion(suggestionId: string): Promise<NotesSuggestion> {
  const dbUrl = await ensureDbUrl();
  return mapNotesSuggestionDto(
    await invokeNotesMutation("notes_reject_suggestion", { dbUrl, suggestionId }),
  );
}

/** Add the local user's emoji reaction to a comment, or remove it when it is already there. */
export async function toggleNotesCommentReaction(
  commentId: string,
  emoji: string,
): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  return mapNotesCommentThreadDto(
    await invokeNotesMutation("notes_toggle_comment_reaction", { dbUrl, commentId, emoji }),
  );
}

/** Silence or restore notifications from replies in one discussion for this device's user. */
export async function setNotesCommentThreadMuted(
  discussionId: string,
  muted: boolean,
): Promise<NotesCommentThread> {
  const dbUrl = await ensureDbUrl();
  const thread = mapNotesCommentThreadDto(
    await invoke<unknown>("notes_set_comment_thread_muted", { dbUrl, discussionId, muted }),
  );
  invalidateNotesNotificationSchedule();
  return thread;
}

export async function getNotesPageNotificationSettings(
  pageId: string,
): Promise<NotesPageNotificationSettings> {
  const dbUrl = await ensureDbUrl();
  return mapNotesPageNotificationSettingsDto(
    await invoke<unknown>("notes_get_page_notification_settings", { dbUrl, pageId }),
  );
}

/** Choose which comment and mention notifications from one page reach this device's user. */
export async function setNotesPageNotificationLevel(
  pageId: string,
  level: NotesPageNotificationLevel,
): Promise<NotesPageNotificationSettings> {
  const dbUrl = await ensureDbUrl();
  const settings = mapNotesPageNotificationSettingsDto(
    await invoke<unknown>("notes_set_page_notification_level", { dbUrl, pageId, level }),
  );
  invalidateNotesNotificationSchedule();
  return settings;
}
