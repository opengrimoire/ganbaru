import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  readArray,
  readBoolean,
  readEnum,
  readNullable,
  readRecord,
  readString,
  readUtcTimestamp,
} from "$lib/chat/validation/readers";
import type { UtcTimestamp } from "$lib/chat/contracts";

/** Emitted with no payload whenever collaboration records or received invitations change. */
export const COLLABORATION_CHANGED_EVENT = "collaboration://changed";

export const COLLABORATION_ERROR_CODES = [
  "invalid_code",
  "invalid_request",
  "key_unavailable",
  "mailbox_exists",
  "relay_unavailable",
  "refused",
  "failed",
] as const;
export type CollaborationErrorCode = (typeof COLLABORATION_ERROR_CODES)[number];

/** Scope kinds as the Rust side names them. */
export const SHARED_SCOPE_KINDS = [
  "project",
  "notes_folder",
  "notes_page",
  "chat_channel",
  "chat_conversation",
] as const;
export type SharedScopeKind = (typeof SHARED_SCOPE_KINDS)[number];

export const COLLABORATION_CAPABILITIES = [
  "comment",
  "edit_tasks",
  "edit_notes",
  "manage_channels",
  "invite",
  "manage_members",
  "manage_space",
] as const;
export type CollaborationCapability = (typeof COLLABORATION_CAPABILITIES)[number];

export const RECEIVED_INVITATION_STATES = ["pending", "accepted", "declined"] as const;
export type ReceivedInvitationState = (typeof RECEIVED_INVITATION_STATES)[number];

export const JOIN_STATUSES = ["waiting", "joined", "ended"] as const;
export type JoinStatus = (typeof JOIN_STATUSES)[number];

export const JOIN_ENDS = ["lapsed", "refused", "removed", "left"] as const;
export type JoinEnd = (typeof JOIN_ENDS)[number];

/** Lowercase hex of the 16-byte invitation id. */
const INVITATION_ID_PATTERN = /^[0-9a-f]{32}$/;

export interface InvitationJoin {
  status: JoinStatus;
  /** Set only when the status is `ended`. */
  end: JoinEnd | null;
  /** Whether this device accepted the invitation and drives the join. */
  onThisDevice: boolean;
}

export interface ReceivedInvitation {
  id: string;
  title: string;
  inviterKey: string;
  /** The inviter's name from contacts, absent for a sender who is not a contact. */
  inviterName: string | null;
  /** Absent for a personal space, which is never offered, or a kind this build does not know. */
  scopeKind: SharedScopeKind | null;
  capabilities: CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  expiresAt: UtcTimestamp;
  state: ReceivedInvitationState;
  /** Kept for review without a prompt, because the sender was not trusted to invite. */
  held: boolean;
  join: InvitationJoin | null;
}

export interface PersonMailboxStatus {
  relayAddress: string;
}

/** A collaboration command failure with the stable code the UI branches on. */
export class CollaborationError extends Error {
  readonly code: CollaborationErrorCode;

  constructor(code: CollaborationErrorCode, message: string) {
    super(message);
    this.name = "CollaborationError";
    this.code = code;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Converts a rejected collaboration command into a typed error; unknown shapes become `failed`. */
export function normalizeCollaborationError(error: unknown): CollaborationError {
  if (error instanceof CollaborationError) return error;
  if (isRecord(error) && typeof error.code === "string" && typeof error.message === "string") {
    const code = (COLLABORATION_ERROR_CODES as readonly string[]).includes(error.code)
      ? (error.code as CollaborationErrorCode)
      : "failed";
    return new CollaborationError(code, error.message);
  }
  if (error instanceof Error) return new CollaborationError("failed", error.message);
  return new CollaborationError("failed", typeof error === "string" ? error : "Collaboration command failed");
}

function readInvitationId(value: unknown, label: string): string {
  const id = readString(value, label);
  if (!INVITATION_ID_PATTERN.test(id)) throw new Error(`${label} must be a 32-digit lowercase hex id`);
  return id;
}

function readJoin(value: unknown, label: string): InvitationJoin {
  const record = readRecord(value, label);
  const status = readEnum(record.status, JOIN_STATUSES, `${label}.status`);
  const end = readNullable(record.end, `${label}.end`, (item, itemLabel) => readEnum(item, JOIN_ENDS, itemLabel));
  if ((status === "ended") !== (end !== null)) {
    throw new Error(`${label}.end must be set exactly when the join ended`);
  }
  return { status, end, onThisDevice: readBoolean(record.onThisDevice, `${label}.onThisDevice`) };
}

function readInvitation(value: unknown, label: string): ReceivedInvitation {
  const record = readRecord(value, label);
  return {
    id: readInvitationId(record.id, `${label}.id`),
    title: readString(record.title, `${label}.title`),
    inviterKey: readString(record.inviterKey, `${label}.inviterKey`),
    inviterName: readNullable(record.inviterName, `${label}.inviterName`, readString),
    scopeKind: readNullable(record.scopeKind, `${label}.scopeKind`, (item, itemLabel) =>
      readEnum(item, SHARED_SCOPE_KINDS, itemLabel),
    ),
    capabilities: readArray(record.capabilities, `${label}.capabilities`, (item, itemLabel) =>
      readEnum(item, COLLABORATION_CAPABILITIES, itemLabel),
    ),
    accessEndsAt: readNullable(record.accessEndsAt, `${label}.accessEndsAt`, readUtcTimestamp),
    expiresAt: readUtcTimestamp(record.expiresAt, `${label}.expiresAt`),
    state: readEnum(record.state, RECEIVED_INVITATION_STATES, `${label}.state`),
    held: readBoolean(record.held, `${label}.held`),
    join: readNullable(record.join, `${label}.join`, readJoin),
  };
}

export function parseReceivedInvitations(value: unknown): ReceivedInvitation[] {
  return readArray(value, "received invitations", readInvitation);
}

export function parsePersonMailbox(value: unknown): PersonMailboxStatus | null {
  return readNullable(value, "person mailbox", (item, label) => {
    const record = readRecord(item, label);
    return { relayAddress: readString(record.relayAddress, `${label}.relayAddress`) };
  });
}

async function invokeCollaboration<T>(
  command: string,
  parse: (value: unknown) => T,
  args?: Record<string, unknown>,
): Promise<T> {
  let value: unknown;
  try {
    value = await invoke<unknown>(command, args);
  } catch (error) {
    throw normalizeCollaborationError(error);
  }
  try {
    return parse(value);
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    throw new CollaborationError("failed", `${command} returned an unexpected response: ${detail}`);
  }
}

/** The mailbox this device polls, or null when it has none. */
export function loadPersonMailbox(): Promise<PersonMailboxStatus | null> {
  return invokeCollaboration("collaboration_mailbox", parsePersonMailbox);
}

/** Creates the person mailbox on the relay a setup code names. The code must not be the one a sync server was added with. */
export function createPersonMailbox(code: string): Promise<void> {
  return invokeCollaboration("collaboration_create_mailbox", () => undefined, { code });
}

/** Received invitations with the join each accepted one started. */
export function listInvitations(): Promise<ReceivedInvitation[]> {
  return invokeCollaboration("collaboration_invitations", parseReceivedInvitations);
}

/** Accepts a pending invitation on this device and sends the acceptance to the inviter. */
export function acceptInvitation(id: string): Promise<ReceivedInvitation[]> {
  return invokeCollaboration("collaboration_accept", parseReceivedInvitations, { request: { id } });
}

export function declineInvitation(id: string): Promise<ReceivedInvitation[]> {
  return invokeCollaboration("collaboration_decline", parseReceivedInvitations, { request: { id } });
}

/** Leaves the space this device joined through the invitation. */
export function leaveSharedSpace(id: string): Promise<ReceivedInvitation[]> {
  return invokeCollaboration("collaboration_leave", parseReceivedInvitations, { request: { id } });
}

/** Calls `handler` whenever collaboration state changes. */
export function onCollaborationChanged(handler: () => void): Promise<UnlistenFn> {
  return listen(COLLABORATION_CHANGED_EVENT, () => handler());
}
