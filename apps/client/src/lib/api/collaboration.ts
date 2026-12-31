import { invoke } from "@tauri-apps/api/core";
import {
  readArray,
  readBoolean,
  readEnum,
  readIdentifier,
  readNonNegativeSafeInteger,
  readNullable,
  readRecord,
  readString,
  readUtcTimestamp,
} from "$lib/utils/readers";
import type { ChatProjectPictureRead, UtcTimestamp } from "$lib/chat/contracts";
import { parseProjectPicture } from "$lib/chat/validation/project-picture";
import { notifyCollaborationChanged } from "$lib/api/collaboration-events";
import { CONTACT_TRUST_KINDS, type ContactTrustKind } from "./contacts";
import { SYNC_RELAY_PROBLEMS, type SyncRelayProblem } from "./sync";
import { isPersonId } from "$lib/contacts/person-id";

export { COLLABORATION_CHANGED_EVENT, onCollaborationChanged } from "$lib/api/collaboration-events";

export const COLLABORATION_ERROR_CODES = [
  "invalid_code",
  "code_expired",
  "code_already_used",
  "own_code",
  "already_owned",
  "invalid_request",
  "key_unavailable",
  "mailbox_exists",
  "relay_unavailable",
  "refused",
  "not_shareable",
  "not_shared",
  "not_permitted",
  "no_mailbox",
  "no_vault_relay",
  "main_device_waiting",
  "has_child_spaces",
  "not_child_space",
  "membership_fixed",
  "child_spaces_closed",
  "holds_others_rows",
  "last_channel_admin",
  "desktop_only",
  "failed",
] as const;
export type CollaborationErrorCode = (typeof COLLABORATION_ERROR_CODES)[number];

/** Codes for failures that can succeed when the same request runs again; every other code is final for that request. */
const RETRYABLE_COLLABORATION_ERROR_CODES: ReadonlySet<CollaborationErrorCode> = new Set(["failed", "relay_unavailable", "key_unavailable", "main_device_waiting"]);

/**
 * Whether running the same request again can succeed, so the surface offers a retry.
 *
 * @param code The failure's code.
 * @returns True for transient failures such as an unreachable server; false for refusals that would fail again.
 */
export function isRetryableCollaborationError(code: CollaborationErrorCode): boolean {
  return RETRYABLE_COLLABORATION_ERROR_CODES.has(code);
}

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
  /** Whether the inviter is an active contact. */
  inviterKnown?: boolean;
  /** The invitation trust granted to the inviter; null when not a contact or unreadable. */
  inviterTrust?: ContactTrustKind | null;
  /** When that trust lapses; null for a grant without an end. */
  inviterTrustExpiresAt?: UtcTimestamp | null;
  /** Whether that trust still permits invitations now. */
  inviterTrustActive?: boolean;
  /** The inviter's verification code, compared out of band. */
  inviterVerificationCode?: string;
  /** Whether accepting makes content from before the acceptance readable. */
  includesHistory?: boolean;
  /** Absent for a personal space, which is never offered, or a kind this build does not know. */
  scopeKind: SharedScopeKind | null;
  capabilities: CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  /** When the inviter signed it, by the inviter's clock; null when unknown. */
  createdAt?: UtcTimestamp | null;
  expiresAt: UtcTimestamp;
  state: ReceivedInvitationState;
  /** Kept for review without a prompt, because the sender was not trusted to invite. */
  held: boolean;
  /** The code the inviter also sees, so the person can check who sent it; absent when the inviter sends none. */
  verificationCode: string | null;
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

/**
 * Reads a list that only a computer holds, such as pending approvals, as empty where the platform refuses it.
 *
 * @param read The list request.
 * @returns The list, or an empty list when the command answers `desktop_only`; every other failure still rejects.
 */
export async function emptyOffDesktop<T>(read: Promise<T[]>): Promise<T[]> {
  try {
    return await read;
  } catch (error) {
    if (normalizeCollaborationError(error).code === "desktop_only") return [];
    throw error;
  }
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

type InviterTrustFields = Pick<
  ReceivedInvitation,
  | "inviterKnown"
  | "inviterTrust"
  | "inviterTrustExpiresAt"
  | "inviterTrustActive"
  | "inviterVerificationCode"
  | "includesHistory"
>;

/** Reads the inviter trust signals, each optional so a response without them still parses. */
function readInviterTrust(record: Record<string, unknown>, label: string): InviterTrustFields {
  const fields: InviterTrustFields = {};
  if (record.inviterKnown !== undefined) {
    fields.inviterKnown = readBoolean(record.inviterKnown, `${label}.inviterKnown`);
  }
  if (record.inviterTrust !== undefined) {
    fields.inviterTrust = readNullable(record.inviterTrust, `${label}.inviterTrust`, (item, itemLabel) =>
      readEnum(item, CONTACT_TRUST_KINDS, itemLabel),
    );
  }
  if (record.inviterTrustExpiresAt !== undefined) {
    fields.inviterTrustExpiresAt = readNullable(
      record.inviterTrustExpiresAt,
      `${label}.inviterTrustExpiresAt`,
      readUtcTimestamp,
    );
  }
  if (record.inviterTrustActive !== undefined) {
    fields.inviterTrustActive = readBoolean(record.inviterTrustActive, `${label}.inviterTrustActive`);
  }
  if (record.inviterVerificationCode !== undefined) {
    fields.inviterVerificationCode = readString(record.inviterVerificationCode, `${label}.inviterVerificationCode`);
  }
  if (record.includesHistory !== undefined) {
    fields.includesHistory = readBoolean(record.includesHistory, `${label}.includesHistory`);
  }
  return fields;
}

function readInvitation(value: unknown, label: string): ReceivedInvitation {
  const record = readRecord(value, label);
  return {
    id: readInvitationId(record.id, `${label}.id`),
    title: readString(record.title, `${label}.title`),
    inviterKey: readString(record.inviterKey, `${label}.inviterKey`),
    inviterName: readNullable(record.inviterName, `${label}.inviterName`, readString),
    ...readInviterTrust(record, label),
    scopeKind: readNullable(record.scopeKind, `${label}.scopeKind`, (item, itemLabel) =>
      readEnum(item, SHARED_SCOPE_KINDS, itemLabel),
    ),
    capabilities: readArray(record.capabilities, `${label}.capabilities`, (item, itemLabel) =>
      readEnum(item, COLLABORATION_CAPABILITIES, itemLabel),
    ),
    accessEndsAt: readNullable(record.accessEndsAt, `${label}.accessEndsAt`, readUtcTimestamp),
    createdAt: record.createdAt === undefined ? null : readNullable(record.createdAt, `${label}.createdAt`, readUtcTimestamp),
    expiresAt: readUtcTimestamp(record.expiresAt, `${label}.expiresAt`),
    state: readEnum(record.state, RECEIVED_INVITATION_STATES, `${label}.state`),
    held: readBoolean(record.held, `${label}.held`),
    verificationCode: record.verificationCode === undefined ? null : readNullable(record.verificationCode, `${label}.verificationCode`, readString),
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

/** Whether a command only reads collaboration state or changes it, which this window's subscribers must hear about. */
type CollaborationCommandKind = "read" | "change";

async function runCollaborationCommand<T>(
  kind: CollaborationCommandKind,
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
  if (kind === "change") notifyCollaborationChanged();
  try {
    return parse(value);
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    throw new CollaborationError("failed", `${command} returned an unexpected response: ${detail}`);
  }
}

/** Runs a command that only reads collaboration state. */
export function invokeCollaboration<T>(command: string, parse: (value: unknown) => T, args?: Record<string, unknown>): Promise<T> {
  return runCollaborationCommand("read", command, parse, args);
}

/**
 * Runs a command that changes collaboration state and, once Rust accepted it, tells this window's subscribers, so a
 * platform without the Rust change event still refreshes right after a local change.
 */
export function invokeCollaborationChange<T>(
  command: string,
  parse: (value: unknown) => T,
  args?: Record<string, unknown>,
): Promise<T> {
  return runCollaborationCommand("change", command, parse, args);
}

/** The mailbox this device polls, or null when it has none. */
export function loadPersonMailbox(): Promise<PersonMailboxStatus | null> {
  return invokeCollaboration("collaboration_mailbox", parsePersonMailbox);
}

/** Creates the person mailbox on the relay a setup code names. The code must not be the one a sync server was added with. */
export function createPersonMailbox(code: string): Promise<void> {
  return invokeCollaborationChange("collaboration_create_mailbox", () => undefined, { code });
}

/** The relay the active vault syncs through when this desktop can create the person mailbox there without a setup code, or null. */
export function loadVaultRelay(): Promise<PersonMailboxStatus | null> {
  return invokeCollaboration("collaboration_vault_relay", parsePersonMailbox);
}

/** Creates the person mailbox on the relay the active vault syncs through, as an admin of the vault, with no setup code. */
export function createPersonMailboxOnVaultRelay(): Promise<void> {
  return invokeCollaborationChange("collaboration_create_mailbox_on_vault_relay", () => undefined);
}

/** Received invitations with the join each accepted one started. */
export function listInvitations(): Promise<ReceivedInvitation[]> {
  return invokeCollaboration("collaboration_invitations", parseReceivedInvitations);
}

/** Accepts a pending invitation on this device and sends the acceptance to the inviter. */
export function acceptInvitation(id: string): Promise<ReceivedInvitation[]> {
  return invokeCollaborationChange("collaboration_accept", parseReceivedInvitations, { request: { id } });
}

export function declineInvitation(id: string): Promise<ReceivedInvitation[]> {
  return invokeCollaborationChange("collaboration_decline", parseReceivedInvitations, { request: { id } });
}

/** The admin who succeeds the person leaving in one private channel. */
export interface ChannelSuccessor {
  channelId: string;
  personKey: string;
}

/**
 * Leaves the space this device joined through the invitation. Each private channel in it the person is the last admin
 * of needs a successor, or Rust refuses with `last_channel_admin`.
 */
export function leaveSharedSpace(id: string, successors: readonly ChannelSuccessor[] = []): Promise<ReceivedInvitation[]> {
  return invokeCollaborationChange("collaboration_leave", parseReceivedInvitations, {
    request: { id, successors: successors.map(({ channelId, personKey }) => ({ channelId, personKey })) },
  });
}

/** A person of a private channel who could become its admin. */
export interface ChannelPerson {
  personKey: string;
  /** Absent for a person no source names, so the UI supplies the localized text. */
  name: string | null;
}

/** A private channel whose last admin is the viewer, with the people who could succeed them. */
export interface SoleAdminChannel {
  channelId: string;
  /** Absent when this vault holds no channel row. */
  name: string | null;
  people: ChannelPerson[];
  /** Project members the channel does not list whom the viewer may add as the next admin. */
  candidates: ChannelPerson[];
}

function readChannelPerson(value: unknown, label: string): ChannelPerson {
  const record = readRecord(value, label);
  return {
    personKey: readString(record.personKey, `${label}.personKey`),
    name: readNullable(record.name, `${label}.name`, readString),
  };
}

function readSoleAdminChannel(value: unknown, label: string): SoleAdminChannel {
  const record = readRecord(value, label);
  return {
    channelId: readString(record.channelId, `${label}.channelId`),
    name: readNullable(record.name, `${label}.name`, readString),
    people: readArray(record.people, `${label}.people`, readChannelPerson),
    candidates: readArray(record.candidates, `${label}.candidates`, readChannelPerson),
  };
}

/** Parses the private channels that block leaving a shared space until each has a successor. */
export function parseSoleAdminChannels(value: unknown): SoleAdminChannel[] {
  return readArray(value, "leave blockers", readSoleAdminChannel);
}

/** The private channels of the space joined through the invitation whose last admin is the viewer. */
export function listLeaveBlockers(id: string): Promise<SoleAdminChannel[]> {
  return invokeCollaboration("collaboration_leave_blockers", parseSoleAdminChannels, { request: { id } });
}

/** Makes a person of a private channel an admin, or takes admin away from them. */
export function setChannelAdmin(channelId: string, personKey: string, admin: boolean): Promise<void> {
  return invokeCollaborationChange("collaboration_set_channel_admin", () => undefined, {
    request: { channelId, personKey, admin },
  });
}

/** Leaves a private channel; the last admin names the person who succeeds them, a project member outside the channel included. */
export function leavePrivateChannel(channelId: string, successorKey: string | null): Promise<void> {
  return invokeCollaborationChange("collaboration_leave_private_channel", () => undefined, {
    request: successorKey === null ? { channelId } : { channelId, successorKey },
  });
}

/** Clears finished invitations from the inbox on this device; the records stay, so a copy that arrives again is still refused. */
export function hideInvitations(ids: readonly string[]): Promise<void> {
  return invokeCollaborationChange("collaboration_hide_invitations", () => undefined, { ids: [...ids] });
}

/** Emitted with `{ invitationId }` when the person opens an invitation notification. */
export const COLLABORATION_NOTIFICATION_OPEN_EVENT = "collaboration-notification-open";

/** One received invitation to announce; names are null when notification content is hidden. */
export interface InvitationNotice {
  id: string;
  title: string | null;
  inviterName: string | null;
  scopeKind: SharedScopeKind | null;
}

function readInvitationNotice(value: unknown, label: string): InvitationNotice {
  const record = readRecord(value, label);
  return {
    id: readInvitationId(record.id, `${label}.id`),
    title: readNullable(record.title, `${label}.title`, readString),
    inviterName: readNullable(record.inviterName, `${label}.inviterName`, readString),
    scopeKind: readNullable(record.scopeKind, `${label}.scopeKind`, (item, itemLabel) =>
      readEnum(item, SHARED_SCOPE_KINDS, itemLabel),
    ),
  };
}

/** Parses the notices `collaboration_claim_invitation_notices` returns. */
export function parseInvitationNotices(value: unknown): InvitationNotice[] {
  return readArray(value, "invitation notices", readInvitationNotice);
}

/**
 * Claims the invitations this device has not announced yet, marking them announced. Returns none
 * during Focus or when invitation notifications are off; refuses with `desktop_only` on Android.
 */
export function claimInvitationNotices(): Promise<InvitationNotice[]> {
  return invokeCollaboration("collaboration_claim_invitation_notices", parseInvitationNotices);
}

/** A desktop notification about one received invitation, with its text already localized. */
export interface CollaborationNotificationRequest {
  title: string;
  body: string;
  openLabel: string;
  invitationId: string;
  /** Whether the app notification sound plays with it. */
  playSound: boolean;
}

/**
 * Shows a desktop notification for an invitation. Opening it emits `COLLABORATION_NOTIFICATION_OPEN_EVENT` with the
 * invitation id and raises the main window; refused on Android.
 *
 * @param request The localized text, the invitation it opens, and whether a sound plays.
 */
export async function showCollaborationNotification(request: CollaborationNotificationRequest): Promise<void> {
  await invoke("show_collaboration_notification", {
    title: request.title,
    body: request.body,
    openLabel: request.openLabel,
    invitationId: request.invitationId,
    playSound: request.playSound,
  });
}

/**
 * Reads the payload of `COLLABORATION_NOTIFICATION_OPEN_EVENT`.
 *
 * @param value The event payload as received.
 * @returns The invitation id the notification named, or null when the payload is not one.
 */
export function parseCollaborationNotificationOpen(value: unknown): string | null {
  try {
    const record = readRecord(value, "collaboration notification open");
    return readInvitationId(record.invitationId, "collaboration notification open.invitationId");
  } catch {
    return null;
  }
}

export const SCOPE_SHARING_STATES = ["private", "pending", "shared"] as const;
export type ScopeSharingState = (typeof SCOPE_SHARING_STATES)[number];

/**
 * Why a private scope cannot be shared from this build and device: its kind is not open in this build (or its shared
 * parent is closed), sharing starts on a computer, no enrolled computer can start a private conversation for this phone,
 * the build founds no space inside a shared one, the viewer does not own the shared parent, another device anchors it,
 * or it holds items other people created in the shared parent.
 */
export const SHARE_BLOCKS = ["not_shareable", "desktop_only", "no_enrolled_desktop", "child_spaces_closed", "not_parent_owner", "parent_anchored_elsewhere", "holds_others_rows"] as const;
export type ShareBlock = (typeof SHARE_BLOCKS)[number];

/**
 * Why the person cannot change from this device whether a private channel is open to its project: it needs a computer,
 * only an admin of the channel opens it, only its owner makes an opened one private again, another device anchors it, or
 * its owner left and no admin remains.
 */
export const CHANNEL_PRIVACY_BLOCKS = ["desktop_only", "not_admin", "not_owner", "anchored_elsewhere", "frozen"] as const;
export type ChannelPrivacyBlock = (typeof CHANNEL_PRIVACY_BLOCKS)[number];

/** Whether a channel that has been private is open to its whole project now, and what stops the person from changing it. */
export interface ChannelPrivacyState {
  opened: boolean;
  block: ChannelPrivacyBlock | null;
}

export const MEMBER_STATUSES = ["active", "expired", "removed", "pending"] as const;
export type MemberStatus = (typeof MEMBER_STATUSES)[number];

export const MEMBER_GRANT_SOURCES = ["owner", "direct", "inherited"] as const;
export type MemberGrantSource = (typeof MEMBER_GRANT_SOURCES)[number];

export const ACCESS_LEVELS = ["can_view", "can_comment", "can_edit", "full_access", "owner"] as const;
export type AccessLevel = (typeof ACCESS_LEVELS)[number];

/** Which source named a person: the own profile, a contact, a member directory row, or none. */
export const PERSON_NAME_SOURCES = ["own", "contact", "member", "unknown"] as const;
export type PersonNameSource = (typeof PERSON_NAME_SOURCES)[number];

export const ISSUED_INVITATION_STATES = ["pending", "accepted", "revoked"] as const;
export type IssuedInvitationState = (typeof ISSUED_INVITATION_STATES)[number];

/** A shared scope root as the Rust side names it. */
export interface ScopeRef {
  kind: SharedScopeKind;
  rootKey: string;
}

export interface ScopeMember {
  personKey: string;
  /** The person id task assignees and activity name the person by. */
  personId: string;
  /** Absent for a person no source names, so the UI supplies the localized text. */
  name: string | null;
  /** Hue in degrees, 0 to 359. */
  hue: number;
  nameSource: PersonNameSource;
  status: MemberStatus;
  source: MemberGrantSource;
  /** Title of the parent space that grants an inherited member's access; null for other members, or when the title is not known. */
  parentTitle: string | null;
  /** Absent for a custom capability mask or an inactive member. */
  level: AccessLevel | null;
  capabilities: CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  isSelf: boolean;
  /** Whether the person administers the private channel the scope is; false for any other scope. */
  channelAdmin: boolean;
  /** For a shared project read by a member who manages its people, how many private channels in it the person started; 0 otherwise. */
  foundedPrivateChannels: number;
}

export interface ScopeInvitation {
  id: string;
  inviteeKey: string;
  name: string | null;
  hue: number;
  capabilities: CollaborationCapability[];
  state: IssuedInvitationState;
  /** Absent when the expiry falls outside what the UI can show. */
  expiresAt: UtcTimestamp | null;
}

export interface ScopeAccess {
  sharing: ScopeSharingState;
  ownCapabilities: CollaborationCapability[];
  isOwner: boolean;
  members: ScopeMember[];
  /** Listed only for a member who may invite or manage members. */
  invitations: ScopeInvitation[];
  /** Whether the scope holds an explicit list of people instead of inheriting its parent space's. Absent from a response that predates the field, which reads as inheriting. */
  restricted: boolean;
  /** Whether this device anchors the scope, which invitations, stopping the share, and ownership transfer require. Absent from a response that predates the field, which reads as true so the commands stay reachable. */
  anchoredHere: boolean;
  /** Whether the scope hangs from a parent space whose members it can inherit. Absent from a response that predates the field, which reads as false. */
  isChild: boolean;
  /** Whether this build lets a scope inside a shared space be founded as a child space of its own. Absent from a response that predates the field, which reads as closed. */
  childSpacesOpen: boolean;
  /** Whether this vault has the mailbox that carries invitations and codes, which inviting anybody requires. Absent from a response that predates the field, which reads as true. */
  invitationsReady: boolean;
  /** Why a private scope cannot be shared from here, so the dialog says so up front; null when it can, and for a pending or shared scope. */
  shareBlock: ShareBlock | null;
  /** Why a chat channel the whole project reads cannot be made private from here; null when it can, and for anything else. */
  privateBlock: ShareBlock | null;
  /** For a private channel, also one opened to its project since; null for anything else, and while the channel is being set up. */
  channelPrivacy: ChannelPrivacyState | null;
  /** For a shared project read by its owner, the items shared on their own earlier inside it and what the project share did to each as the space logs now say, so a pending or refused join shows. Empty otherwise, and absent from a response that predates the field. */
  earlierShares: EarlierShare[];
  /** How the changes of a shared scope travel; absent for a private or pending one. */
  delivery?: ScopeDelivery;
  /** Whether the scope is a private channel whose owner left and no admin remains to take it over, so nobody can be added or removed. */
  channelFrozen: boolean;
}

export const RELAY_UNNAMED_REASONS = [
  "unreachable",
  "busy",
  "relayNeedsUpdate",
  "deviceNeedsUpdate",
  "claimLimit",
  "notAdmin",
  "failed",
] as const;
/** Why a space could not name the sharer's relay and stays direct meanwhile. */
export type RelayUnnamedReason = (typeof RELAY_UNNAMED_REASONS)[number];

const SCOPE_RELAY_KINDS = ["none", "unnamed", "unknown", "carried", "failing"] as const;

/** Where the relay of a shared scope stands. */
export type ScopeRelay =
  /** The space names no relay, so its devices reach each other directly. `ownServer` when the viewer's vault has a server that delivers to other people. */
  | { kind: "none"; ownServer: boolean }
  | { kind: "unnamed"; reason: RelayUnnamedReason }
  /** The space names a relay that no pass of this app run used yet, or the delivery could not be read. */
  | { kind: "unknown" }
  /** The last pass used the relay. */
  | { kind: "carried"; passAtMs: number }
  /** The last pass of the relay met a problem. */
  | { kind: "failing"; problem: SyncRelayProblem; passAtMs: number };

export const LAPSED_CHANGES = ["add", "access", "remove"] as const;

/** A people change made on this device that waited too long to be accepted, so the person makes it again. */
export interface ScopeLapsedChange {
  change: (typeof LAPSED_CHANGES)[number];
  personKey: string;
  name: string | null;
  /** Whether the change still fits the scope, so it can be sent again in one action instead of made anew. */
  resendable: boolean;
}

/** How the changes of a shared scope travel, with at most one lapsed change for each person, newest first. */
export interface ScopeDelivery {
  relay: ScopeRelay;
  lapsed: ScopeLapsedChange[];
}

/** What sharing a whole project did to an item inside it that was shared on its own earlier: `requested` is a join the anchor has not accepted yet, and `joined` one it accepted. */
export const EARLIER_SHARE_EFFECTS = ["requested", "joined", "not_owner", "anchored_elsewhere", "has_child_spaces", "not_joined"] as const;
export type EarlierShareEffect = (typeof EARLIER_SHARE_EFFECTS)[number];

/** An item inside a project that was shared on its own before the project. */
export interface EarlierShare {
  kind: SharedScopeKind;
  rootKey: string;
  title: string;
  /** How many people other than the owner hold access to it. */
  others: number;
  effect: EarlierShareEffect;
}

/** Most earlier shares a project lists, as the backend bounds them. */
export const MAX_EARLIER_SHARES = 200;

function readEarlierShare(value: unknown, label: string): EarlierShare {
  const record = readRecord(value, label);
  return {
    kind: readEnum(record.kind, SHARED_SCOPE_KINDS, `${label}.kind`),
    rootKey: readString(record.rootKey, `${label}.rootKey`),
    title: readString(record.title, `${label}.title`),
    others: readNonNegativeSafeInteger(record.others, `${label}.others`),
    effect: readEnum(record.effect, EARLIER_SHARE_EFFECTS, `${label}.effect`),
  };
}

/** Reads the earlier shares of a project, refusing more than a project lists. */
export function parseEarlierShares(value: unknown, label = "earlier shares"): EarlierShare[] {
  const shares = readArray(value, label, readEarlierShare);
  if (shares.length > MAX_EARLIER_SHARES) throw new Error(`${label} lists more than ${MAX_EARLIER_SHARES} shares`);
  return shares;
}

/** What a share did: to each share made earlier inside a project, and to the Chat agents its tasks named. */
export interface ShareOutcome {
  /** The shares made earlier inside the project and what the share did to each. */
  earlierShares: EarlierShare[];
  /** How many agent entries the share took off the project's tasks and person fields, since the space cannot resolve them. */
  removedAgents: number;
}

/** Reads what a share did. */
export function parseShareOutcome(value: unknown, label = "share outcome"): ShareOutcome {
  const record = readRecord(value, label);
  return {
    earlierShares: parseEarlierShares(record.earlierShares, `${label}.earlierShares`),
    removedAgents: readNonNegativeSafeInteger(record.removedAgents, `${label}.removedAgents`),
  };
}

const MAX_HUE = 359;

function readHue(value: unknown, label: string): number {
  const hue = readNonNegativeSafeInteger(value, label);
  if (hue > MAX_HUE) throw new Error(`${label} must be a hue below 360`);
  return hue;
}

function readCapabilities(value: unknown, label: string): CollaborationCapability[] {
  return readArray(value, label, (item, itemLabel) => readEnum(item, COLLABORATION_CAPABILITIES, itemLabel));
}

function readPersonId(value: unknown, label: string): string {
  if (!isPersonId(value)) throw new Error(`${label} must be a person id`);
  return value;
}

function readScopeMember(value: unknown, label: string): ScopeMember {
  const record = readRecord(value, label);
  return {
    personKey: readString(record.personKey, `${label}.personKey`),
    personId: readPersonId(record.personId, `${label}.personId`),
    name: readNullable(record.name, `${label}.name`, readString),
    hue: readHue(record.hue, `${label}.hue`),
    nameSource: readEnum(record.nameSource, PERSON_NAME_SOURCES, `${label}.nameSource`),
    status: readEnum(record.status, MEMBER_STATUSES, `${label}.status`),
    source: readEnum(record.source, MEMBER_GRANT_SOURCES, `${label}.source`),
    parentTitle: record.parentTitle === undefined ? null : readNullable(record.parentTitle, `${label}.parentTitle`, readString),
    level: readNullable(record.level, `${label}.level`, (item, itemLabel) => readEnum(item, ACCESS_LEVELS, itemLabel)),
    capabilities: readCapabilities(record.capabilities, `${label}.capabilities`),
    accessEndsAt: readNullable(record.accessEndsAt, `${label}.accessEndsAt`, readUtcTimestamp),
    isSelf: readBoolean(record.isSelf, `${label}.isSelf`),
    channelAdmin: readBoolean(record.channelAdmin, `${label}.channelAdmin`),
    foundedPrivateChannels: readNonNegativeSafeInteger(record.foundedPrivateChannels, `${label}.foundedPrivateChannels`),
  };
}

function readScopeInvitation(value: unknown, label: string): ScopeInvitation {
  const record = readRecord(value, label);
  return {
    id: readInvitationId(record.id, `${label}.id`),
    inviteeKey: readString(record.inviteeKey, `${label}.inviteeKey`),
    name: readNullable(record.name, `${label}.name`, readString),
    hue: readHue(record.hue, `${label}.hue`),
    capabilities: readCapabilities(record.capabilities, `${label}.capabilities`),
    state: readEnum(record.state, ISSUED_INVITATION_STATES, `${label}.state`),
    expiresAt: readNullable(record.expiresAt, `${label}.expiresAt`, readUtcTimestamp),
  };
}

function readScopeRelay(value: unknown, label: string): ScopeRelay {
  const record = readRecord(value, label);
  const kind = readEnum(record.kind, SCOPE_RELAY_KINDS, `${label}.kind`);
  switch (kind) {
    case "unnamed":
      return { kind, reason: readEnum(record.reason, RELAY_UNNAMED_REASONS, `${label}.reason`) };
    case "failing":
      return {
        kind,
        problem: readEnum(record.problem, SYNC_RELAY_PROBLEMS, `${label}.problem`),
        passAtMs: readNonNegativeSafeInteger(record.passAtMs, `${label}.passAtMs`),
      };
    case "carried":
      return { kind, passAtMs: readNonNegativeSafeInteger(record.passAtMs, `${label}.passAtMs`) };
    case "none":
      return { kind, ownServer: readBoolean(record.ownServer, `${label}.ownServer`) };
    case "unknown":
      return { kind };
  }
}

function readScopeLapsedChange(value: unknown, label: string): ScopeLapsedChange {
  const record = readRecord(value, label);
  return {
    change: readEnum(record.change, LAPSED_CHANGES, `${label}.change`),
    personKey: readString(record.personKey, `${label}.personKey`),
    name: readNullable(record.name, `${label}.name`, readString),
    resendable: readBoolean(record.resendable, `${label}.resendable`),
  };
}

function readScopeDelivery(value: unknown, label: string): ScopeDelivery {
  const record = readRecord(value, label);
  return {
    relay: readScopeRelay(record.relay, `${label}.relay`),
    lapsed: readArray(record.lapsed, `${label}.lapsed`, readScopeLapsedChange),
  };
}

function readChannelPrivacy(value: unknown, label: string): ChannelPrivacyState {
  const record = readRecord(value, label);
  return {
    opened: readBoolean(record.opened, `${label}.opened`),
    block: readNullable(record.block, `${label}.block`, (item, itemLabel) => readEnum(item, CHANNEL_PRIVACY_BLOCKS, itemLabel)),
  };
}

export function parseScopeAccess(value: unknown): ScopeAccess {
  const record = readRecord(value, "scope access");
  const access: ScopeAccess = {
    sharing: readEnum(record.sharing, SCOPE_SHARING_STATES, "scope access.sharing"),
    ownCapabilities: readCapabilities(record.ownCapabilities, "scope access.ownCapabilities"),
    isOwner: readBoolean(record.isOwner, "scope access.isOwner"),
    members: readArray(record.members, "scope access.members", readScopeMember),
    invitations: readArray(record.invitations, "scope access.invitations", readScopeInvitation),
    restricted: record.restricted === undefined ? false : readBoolean(record.restricted, "scope access.restricted"),
    anchoredHere: record.anchoredHere === undefined ? true : readBoolean(record.anchoredHere, "scope access.anchoredHere"),
    isChild: record.isChild === undefined ? false : readBoolean(record.isChild, "scope access.isChild"),
    childSpacesOpen: record.childSpacesOpen === undefined ? false : readBoolean(record.childSpacesOpen, "scope access.childSpacesOpen"),
    invitationsReady: record.invitationsReady === undefined ? true : readBoolean(record.invitationsReady, "scope access.invitationsReady"),
    shareBlock: readNullable(record.shareBlock, "scope access.shareBlock", (item, label) => readEnum(item, SHARE_BLOCKS, label)),
    privateBlock: readNullable(record.privateBlock, "scope access.privateBlock", (item, label) => readEnum(item, SHARE_BLOCKS, label)),
    channelPrivacy: readNullable(record.channelPrivacy, "scope access.channelPrivacy", readChannelPrivacy),
    earlierShares: record.earlierShares === undefined ? [] : parseEarlierShares(record.earlierShares, "scope access.earlierShares"),
    ...(record.delivery == null ? {} : { delivery: readScopeDelivery(record.delivery, "scope access.delivery") }),
    channelFrozen: readBoolean(record.channelFrozen, "scope access.channelFrozen"),
  };
  if (access.sharing !== "shared" && (access.members.length > 0 || access.isOwner)) {
    throw new Error("scope access lists members only for a shared scope");
  }
  return access;
}

function scopeArg(scope: ScopeRef): { kind: SharedScopeKind; rootKey: string } {
  return { kind: scope.kind, rootKey: scope.rootKey };
}

/** How the scope is shared, with its members and, for managers, the invitations issued for it. */
export function loadScopeAccess(scope: ScopeRef): Promise<ScopeAccess> {
  return invokeCollaboration("collaboration_scope_access", parseScopeAccess, { scope: scopeArg(scope) });
}

/** Proposes a new access for a member; the list changes once the space's anchor applies it. */
export function setMemberAccess(
  scope: ScopeRef,
  personKey: string,
  capabilities: CollaborationCapability[],
  accessEndsAt: UtcTimestamp | null,
): Promise<void> {
  return invokeCollaborationChange("collaboration_set_access", () => undefined, {
    request: { scope: scopeArg(scope), personKey, capabilities, accessEndsAt },
  });
}

/** Makes the scope hold an explicit list of people (restricted) or inherit its parent space's again. Returns the scope's access afterwards. */
export function setScopeRestricted(scope: ScopeRef, restricted: boolean): Promise<ScopeAccess> {
  return invokeCollaborationChange("collaboration_set_restricted", parseScopeAccess, {
    request: { scope: scopeArg(scope), restricted },
  });
}

/** Proposes removing a person from the scope; a person may always remove themselves. */
export function removeMember(scope: ScopeRef, personKey: string): Promise<void> {
  return invokeCollaborationChange("collaboration_remove_person", () => undefined, {
    request: { scope: scopeArg(scope), personKey },
  });
}

/** Makes again the lapsed people change of this device that names the person, after the native side checks it still fits the scope. */
export function sendLapsedAgain(scope: ScopeRef, personKey: string): Promise<void> {
  return invokeCollaborationChange("collaboration_send_lapsed_again", () => undefined, {
    request: { scope: scopeArg(scope), personKey },
  });
}

/** Withdraws a pending invitation issued for the scope. */
export function withdrawInvitation(scope: ScopeRef, id: string): Promise<void> {
  return invokeCollaborationChange("collaboration_withdraw_invitation", () => undefined, {
    request: { scope: scopeArg(scope), id },
  });
}

/** A shared root this vault holds, as the shared badges, "Shared with me", and the capability guard read it. */
export interface SharedScope extends ScopeRef {
  /** `pending` while the root waits to be bound to its space, `shared` once bound. */
  sharing: Exclude<ScopeSharingState, "private">;
  isOwner: boolean;
  /** This person's standing in the space; null while pending or when the space does not record the person. */
  ownStatus: MemberStatus | null;
  /** What this person may do now, empty unless active. */
  ownCapabilities: CollaborationCapability[];
  /** How many people other than this person hold active access. */
  otherPeople: number;
  /** The root's title as this vault holds it; null for a conversation or a root this vault does not hold. */
  title: string | null;
  /** Whether this device keeps the root without the project above it. */
  heldWithoutParent: boolean;
  /** The ancestor title the owners chose to show above a root held without its project. */
  contextTitle: string | null;
}

function readSharedScope(value: unknown, label: string): SharedScope {
  const record = readRecord(value, label);
  return {
    kind: readEnum(record.kind, SHARED_SCOPE_KINDS, `${label}.kind`),
    rootKey: readString(record.rootKey, `${label}.rootKey`),
    sharing: readEnum(record.sharing, ["pending", "shared"] as const, `${label}.sharing`),
    isOwner: readBoolean(record.isOwner, `${label}.isOwner`),
    ownStatus: readNullable(record.ownStatus, `${label}.ownStatus`, (item, itemLabel) => readEnum(item, MEMBER_STATUSES, itemLabel)),
    ownCapabilities: readCapabilities(record.ownCapabilities, `${label}.ownCapabilities`),
    otherPeople: readNonNegativeSafeInteger(record.otherPeople, `${label}.otherPeople`),
    title: readNullable(record.title, `${label}.title`, readString),
    heldWithoutParent: readBoolean(record.heldWithoutParent, `${label}.heldWithoutParent`),
    contextTitle: readNullable(record.contextTitle, `${label}.contextTitle`, readString),
  };
}

/** Reads the shared roots list. */
export function parseSharedScopes(value: unknown): SharedScope[] {
  return readArray(value, "shared scopes", readSharedScope);
}

/** A shared root that people elsewhere reach through this vault's server. */
export interface DeliveredScope extends ScopeRef {
  /** Null when it is empty, not held here, or the root is a conversation. */
  title: string | null;
}

function readDeliveredScope(value: unknown, label: string): DeliveredScope {
  const record = readRecord(value, label);
  return {
    kind: readEnum(record.kind, SHARED_SCOPE_KINDS, `${label}.kind`),
    rootKey: readString(record.rootKey, `${label}.rootKey`),
    title: readNullable(record.title, `${label}.title`, readString),
  };
}

/** The shared roots that stop reaching people elsewhere when this vault's server stops delivering. */
export function listDeliveredScopes(): Promise<DeliveredScope[]> {
  return invokeCollaboration("collaboration_delivered_scopes", (value) => readArray(value, "delivered scopes", readDeliveredScope));
}

/** Every shared root this vault holds, with this person's standing in each; empty without a person identity. */
export function listSharedScopes(): Promise<SharedScope[]> {
  return invokeCollaboration("collaboration_shared_scopes", parseSharedScopes);
}

/**
 * Shares the scope as a new space. A kind the build does not open is refused with `not_shareable`, and a vault without
 * an invitations mailbox with `no_mailbox`. Sharing a project brings in the items shared on their own inside it and
 * returns what it did to each, along with how many Chat agents it took off the project's tasks because the space cannot
 * resolve them.
 */
export function shareScope(scope: ScopeRef): Promise<ShareOutcome> {
  return invokeCollaborationChange("collaboration_share", (value) => parseShareOutcome(value), {
    scope: scopeArg(scope),
  });
}

/**
 * Asks again for an earlier share inside the shared project `project` to follow it, after its join was refused. Only the project's owner on the anchoring desktop asks; the result is the share's
 * effect afterwards.
 */
export function adoptEarlierShare(project: ScopeRef, share: ScopeRef): Promise<EarlierShare> {
  return invokeCollaborationChange("collaboration_adopt_earlier_share", (value) => readEarlierShare(value, "earlier share"), {
    request: { project: scopeArg(project), share: scopeArg(share) },
  });
}

/** What the invitation offers the invitee. */
export interface InvitationOffer {
  /** The scope's name as the invitee sees it before joining. */
  title: string;
  capabilities: CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
}

/** An issued invitation, with its pasteable text for a code or QR when it did not reach the invitee's mailbox. */
export interface IssuedInvitation {
  id: string;
  expiresAt: UtcTimestamp | null;
  delivered: boolean;
  text: string;
}

export function parseIssuedInvitation(value: unknown): IssuedInvitation {
  const record = readRecord(value, "issued invitation");
  return {
    id: readInvitationId(record.id, "issued invitation.id"),
    expiresAt: readNullable(record.expiresAt, "issued invitation.expiresAt", readUtcTimestamp),
    delivered: readBoolean(record.delivered, "issued invitation.delivered"),
    text: readString(record.text, "issued invitation.text"),
  };
}

/** Invites a person to the scope. Refused with `no_mailbox` on a device that polls no person mailbox, and issued only on the device that anchors the scope. */
export function issueInvitation(scope: ScopeRef, personKey: string, offer: InvitationOffer): Promise<IssuedInvitation> {
  return invokeCollaborationChange("collaboration_issue_invitation", parseIssuedInvitation, {
    request: {
      scope: scopeArg(scope),
      personKey,
      title: offer.title,
      capabilities: offer.capabilities,
      accessEndsAt: offer.accessEndsAt,
    },
  });
}

/** Stops sharing the scope; only the owner on the anchoring device may, and not while other spaces hang from it. */
export function stopSharingScope(scope: ScopeRef): Promise<void> {
  return invokeCollaborationChange("collaboration_stop_sharing", () => undefined, { scope: scopeArg(scope) });
}

/** Offers ownership to another active member through their mailbox; the member accepts or declines with `answerTransferOffer`. Refused with `has_child_spaces` when other spaces hang from the scope, and offered only from the device that anchors it. */
export function transferOwnership(scope: ScopeRef, personKey: string): Promise<void> {
  return invokeCollaborationChange("collaboration_transfer_ownership", () => undefined, {
    request: { scope: scopeArg(scope), personKey },
  });
}

/** An invitation code this device issued, with the pasteable text to hand to the person invited. */
export interface IssuedCode {
  id: string;
  text: string;
  expiresAt: UtcTimestamp | null;
}

/** The inviter of a redeemed code, with the verification code both people can compare. */
export interface RedeemedCode {
  inviterKey: string;
  inviterName: string | null;
  verificationCode: string;
}

/** The project a shared item belongs to on this device, with what its avatar draws. */
export interface SharedItemProject {
  name: string;
  picture: ChatProjectPictureRead;
}

/** Reads the project of a shared item; a build that does not send it reads as none. */
function readSharedItemProject(value: unknown, label: string): SharedItemProject | null {
  if (value === undefined || value === null) return null;
  const record = readRecord(value, label);
  return {
    name: readString(record.name, `${label}.name`),
    picture: parseProjectPicture(record.picture, `${label}.picture`),
  };
}

export const PENDING_APPROVAL_STATES = ["redeemed", "approved"] as const;
export type PendingApprovalState = (typeof PENDING_APPROVAL_STATES)[number];

/** A redemption of a code this device issued: waiting for a decision, or approved with its invitation not yet issued. */
export interface PendingApproval {
  codeId: string;
  state: PendingApprovalState;
  redeemerKey: string;
  redeemerName: string | null;
  /** Shown while the redemption waits, so the inviter can compare it with the redeemer. */
  verificationCode: string | null;
  scopeKind: SharedScopeKind;
  rootKey: string;
  title: string;
  /** The project the item belongs to on this device; null or absent when it is not held here. */
  project?: SharedItemProject | null;
  capabilities: CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  /** When the redemption arrived; null once approved or when unknown. */
  redeemedAt?: UtcTimestamp | null;
  /** The invitation an approval issued that has not reached the redeemer's mailbox yet, with its pasteable text; absent before it is issued. */
  invitation?: UndeliveredInvitation;
}

/** An issued invitation still waiting for delivery; the mailbox pass keeps retrying it. */
export interface UndeliveredInvitation {
  id: string;
  expiresAt: UtcTimestamp | null;
  text: string;
}

function readUndeliveredInvitation(value: unknown, label: string): UndeliveredInvitation {
  const record = readRecord(value, label);
  return {
    id: readInvitationId(record.id, `${label}.id`),
    expiresAt: readNullable(record.expiresAt, `${label}.expiresAt`, readUtcTimestamp),
    text: readString(record.text, `${label}.text`),
  };
}

export function parseIssuedCode(value: unknown): IssuedCode {
  const record = readRecord(value, "issued code");
  return {
    id: readInvitationId(record.id, "issued code.id"),
    text: readString(record.text, "issued code.text"),
    expiresAt: readNullable(record.expiresAt, "issued code.expiresAt", readUtcTimestamp),
  };
}

export function parseRedeemedCode(value: unknown): RedeemedCode {
  const record = readRecord(value, "redeemed code");
  return {
    inviterKey: readString(record.inviterKey, "redeemed code.inviterKey"),
    inviterName: readNullable(record.inviterName, "redeemed code.inviterName", readString),
    verificationCode: readString(record.verificationCode, "redeemed code.verificationCode"),
  };
}

function readPendingApproval(value: unknown, label: string): PendingApproval {
  const record = readRecord(value, label);
  const approval: PendingApproval = {
    codeId: readInvitationId(record.codeId, `${label}.codeId`),
    state: readEnum(record.state, PENDING_APPROVAL_STATES, `${label}.state`),
    redeemerKey: readString(record.redeemerKey, `${label}.redeemerKey`),
    redeemerName: readNullable(record.redeemerName, `${label}.redeemerName`, readString),
    verificationCode: readNullable(record.verificationCode, `${label}.verificationCode`, readString),
    scopeKind: readEnum(record.scopeKind, SHARED_SCOPE_KINDS, `${label}.scopeKind`),
    rootKey: readString(record.rootKey, `${label}.rootKey`),
    title: readString(record.title, `${label}.title`),
    project: readSharedItemProject(record.project, `${label}.project`),
    capabilities: readCapabilities(record.capabilities, `${label}.capabilities`),
    accessEndsAt: readNullable(record.accessEndsAt, `${label}.accessEndsAt`, readUtcTimestamp),
    redeemedAt: record.redeemedAt === undefined ? null : readNullable(record.redeemedAt, `${label}.redeemedAt`, readUtcTimestamp),
  };
  if ((approval.state === "redeemed") !== (approval.verificationCode !== null)) {
    throw new Error(`${label}.verificationCode must be set exactly while the redemption waits`);
  }
  if (record.invitation !== undefined) {
    if (approval.state !== "approved") {
      throw new Error(`${label}.invitation is only set on an approved redemption`);
    }
    approval.invitation = readUndeliveredInvitation(record.invitation, `${label}.invitation`);
  }
  return approval;
}

export function parsePendingApprovals(value: unknown): PendingApproval[] {
  return readArray(value, "pending approvals", readPendingApproval);
}

/**
 * Issues an invitation code for the scope, redeemable until `expiresAt`, or for the longest lifetime, one week, when it
 * is null. Refused with `no_mailbox` on a device that polls no person mailbox, and issued only on the device that
 * anchors the scope.
 */
export function createInvitationCode(scope: ScopeRef, offer: InvitationOffer, expiresAt: UtcTimestamp | null = null): Promise<IssuedCode> {
  return invokeCollaborationChange("collaboration_create_code", parseIssuedCode, {
    request: {
      scope: scopeArg(scope),
      title: offer.title,
      capabilities: offer.capabilities,
      accessEndsAt: offer.accessEndsAt,
      expiresAt,
    },
  });
}

/** Redeems a pasted invitation code; the inviter sees the redemption and decides whether to invite. Refused with `invalid_code` for text that is not a current code. */
export function redeemInvitationCode(text: string): Promise<RedeemedCode> {
  return invokeCollaborationChange("collaboration_redeem_code", parseRedeemedCode, { request: { text } });
}

/** The most waiting codes and known invitations per code the native side keeps; a longer list is not one it sent. */
const MAX_WAITING_CODES = 64;
const MAX_KNOWN_INVITATIONS = 64;

/** Where a redeemed code stands: still waiting, or refused by its inviter as revoked or expired, so no approval follows. */
export const WAITING_REDEMPTION_STATES = ["waiting", "revoked", "expired"] as const;
export type WaitingRedemptionState = (typeof WAITING_REDEMPTION_STATES)[number];

/** A code this device redeemed that waits for the inviter's approval, kept across restarts until it lapses or is removed. */
export interface WaitingRedemption {
  codeId: string;
  result: RedeemedCode;
  /** Invitations from the inviter already listed when the code was redeemed; a new one ends the wait. */
  knownInvitationIds: string[];
  state: WaitingRedemptionState;
}

function readWaitingRedemption(value: unknown, label: string): WaitingRedemption {
  const record = readRecord(value, label);
  const known = readArray(record.knownInvitationIds, `${label}.knownInvitationIds`, readInvitationId);
  if (known.length > MAX_KNOWN_INVITATIONS) throw new Error(`${label}.knownInvitationIds lists more than ${MAX_KNOWN_INVITATIONS} invitations`);
  return {
    codeId: readInvitationId(record.codeId, `${label}.codeId`),
    result: parseRedeemedCode(record),
    knownInvitationIds: known,
    state: readEnum(record.state, WAITING_REDEMPTION_STATES, `${label}.state`),
  };
}

export function parseWaitingRedemptions(value: unknown): WaitingRedemption[] {
  const waiting = readArray(value, "waiting codes", readWaitingRedemption);
  if (waiting.length > MAX_WAITING_CODES) throw new Error(`waiting codes lists more than ${MAX_WAITING_CODES} codes`);
  return waiting;
}

/** Codes this device redeemed that still wait for approval. Refused with `desktop_only` on a phone. */
export function listWaitingRedemptions(): Promise<WaitingRedemption[]> {
  return invokeCollaboration("collaboration_waiting_codes", parseWaitingRedemptions);
}

/** Stops listing the codes redeemed from `inviterKey` as waiting. */
export function forgetWaitingRedemption(inviterKey: string): Promise<void> {
  return invokeCollaborationChange("collaboration_forget_waiting_code", () => undefined, { inviterKey });
}

/** Redemptions of codes this device issued that wait for a decision. */
export function listPendingApprovals(): Promise<PendingApproval[]> {
  return invokeCollaboration("collaboration_pending_approvals", parsePendingApprovals);
}

/** Approves or declines a redemption. An approval returns the invitation it issued; a decline returns null. */
export function answerCodeRedemption(codeId: string, approve: boolean): Promise<IssuedInvitation | null> {
  return invokeCollaboration(
    "collaboration_approve",
    (value) => readNullable(value, "code answer", (item) => parseIssuedInvitation(item)),
    { request: { codeId, approve } },
  );
}

export const SCOPE_CODE_STATES = ["issued", "redeemed"] as const;
export type ScopeCodeState = (typeof SCOPE_CODE_STATES)[number];

/** An outstanding code this device issued for a scope. */
export interface ScopeCode {
  id: string;
  state: ScopeCodeState;
  issuedAt: UtcTimestamp;
  /** When the code stops being redeemable, or, once redeemed, when its approval lapses. */
  expiresAt: UtcTimestamp;
  /** The redeemer's name once redeemed, when it is fit to show. */
  redeemerName: string | null;
  /** The access an approval grants, kept on this device, so it changes without a new code. */
  capabilities: CollaborationCapability[];
  /** The pasteable text while nobody used the code, so its issuer can copy it again. */
  text: string | null;
}

function readScopeCode(value: unknown, label: string): ScopeCode {
  const record = readRecord(value, label);
  const code: ScopeCode = {
    id: readInvitationId(record.id, `${label}.id`),
    state: readEnum(record.state, SCOPE_CODE_STATES, `${label}.state`),
    issuedAt: readUtcTimestamp(record.issuedAt, `${label}.issuedAt`),
    expiresAt: readUtcTimestamp(record.expiresAt, `${label}.expiresAt`),
    redeemerName: readNullable(record.redeemerName, `${label}.redeemerName`, readString),
    capabilities: readCapabilities(record.capabilities, `${label}.capabilities`),
    text: readNullable(record.text, `${label}.text`, readString),
  };
  if (code.state === "issued" && code.redeemerName !== null) {
    throw new Error(`${label}.redeemerName is only set on a redeemed code`);
  }
  if ((code.state === "issued") !== (code.text !== null)) {
    throw new Error(`${label}.text must be set exactly while the code is unused`);
  }
  return code;
}

export function parseScopeCodes(value: unknown): ScopeCode[] {
  return readArray(value, "scope codes", readScopeCode);
}

/** The outstanding codes this device issued for the scope, oldest first; refused with `desktop_only` on Android. */
export function listScopeCodes(scope: ScopeRef): Promise<ScopeCode[]> {
  return invokeCollaboration("collaboration_scope_codes", parseScopeCodes, { request: { scope: scopeArg(scope) } });
}

/** Revokes an outstanding code this device issued. Refused with `refused` when it is unknown, issued elsewhere, or no longer outstanding. */
export function revokeInvitationCode(codeId: string): Promise<void> {
  return invokeCollaborationChange("collaboration_revoke_code", () => undefined, { request: { codeId } });
}

/**
 * Changes the access an outstanding code offers, and its expiry to `expiresAt` when given, as when the code follows its
 * level's default expiry. Both are kept on this device, so the code stays the same.
 */
export function setInvitationCodeAccess(codeId: string, capabilities: readonly CollaborationCapability[], expiresAt: UtcTimestamp | null = null): Promise<void> {
  const request = expiresAt === null ? { codeId, capabilities: [...capabilities] } : { codeId, capabilities: [...capabilities], expiresAt };
  return invokeCollaborationChange("collaboration_set_code_access", () => undefined, { request });
}

/**
 * Changes when an unused code stops working to `expiresAt`, or one week from now when null, held within the week the
 * code was signed for. The expiry is kept on this device, so the code stays the same.
 */
export function setInvitationCodeExpiry(codeId: string, expiresAt: UtcTimestamp | null): Promise<void> {
  return invokeCollaborationChange("collaboration_set_code_expiry", () => undefined, { request: { codeId, expiresAt } });
}

export const TRANSFER_DIRECTIONS = ["sent", "received"] as const;
export type TransferDirection = (typeof TRANSFER_DIRECTIONS)[number];
export const TRANSFER_OFFER_STATES = ["open", "accepted"] as const;
export type TransferOfferState = (typeof TRANSFER_OFFER_STATES)[number];

/** An ownership offer this device sent as owner or holds as the candidate. Ownership moves only once the space log records the take. */
export interface TransferOffer {
  offerId: string;
  direction: TransferDirection;
  state: TransferOfferState;
  spaceId: string;
  /** The scope the space shares on this device, null when its root is not known here. */
  scopeKind: SharedScopeKind | null;
  rootKey: string | null;
  ownerKey: string;
  candidateKey: string;
  /** The item's title as this vault holds it, null for a conversation or an item not held here. */
  title: string | null;
  /** The project the item belongs to on this device; null or absent when it is not held here. */
  project?: SharedItemProject | null;
  /** The other person's contact name, when one is stored. */
  otherName: string | null;
  offeredAt: UtcTimestamp | null;
  expiresAt: UtcTimestamp | null;
}

/** The longest item title the native side sends with an offer, in UTF-8 bytes, matching the invitation title bound. */
const MAX_TRANSFER_TITLE_BYTES = 160;

function readTransferTitle(value: unknown, label: string): string {
  const title = readString(value, label);
  if (new TextEncoder().encode(title).length > MAX_TRANSFER_TITLE_BYTES) throw new Error(`${label} is longer than ${MAX_TRANSFER_TITLE_BYTES} bytes`);
  return title;
}

function readTransferOffer(value: unknown, label: string): TransferOffer {
  const record = readRecord(value, label);
  const offer: TransferOffer = {
    offerId: readInvitationId(record.offerId, `${label}.offerId`),
    direction: readEnum(record.direction, TRANSFER_DIRECTIONS, `${label}.direction`),
    state: readEnum(record.state, TRANSFER_OFFER_STATES, `${label}.state`),
    spaceId: readInvitationId(record.spaceId, `${label}.spaceId`),
    scopeKind: readNullable(record.scopeKind, `${label}.scopeKind`, (item, itemLabel) =>
      readEnum(item, SHARED_SCOPE_KINDS, itemLabel),
    ),
    rootKey: readNullable(record.rootKey, `${label}.rootKey`, readString),
    ownerKey: readString(record.ownerKey, `${label}.ownerKey`),
    candidateKey: readString(record.candidateKey, `${label}.candidateKey`),
    title: readNullable(record.title, `${label}.title`, readTransferTitle),
    project: readSharedItemProject(record.project, `${label}.project`),
    otherName: readNullable(record.otherName, `${label}.otherName`, readString),
    offeredAt: readNullable(record.offeredAt, `${label}.offeredAt`, readUtcTimestamp),
    expiresAt: readNullable(record.expiresAt, `${label}.expiresAt`, readUtcTimestamp),
  };
  if ((offer.scopeKind === null) !== (offer.rootKey === null)) {
    throw new Error(`${label}.rootKey must be set exactly with its scope kind`);
  }
  return offer;
}

export function parseTransferOffers(value: unknown): TransferOffer[] {
  return readArray(value, "transfer offers", readTransferOffer);
}

/** The ownership offers this device sent or holds. */
export function listTransferOffers(): Promise<TransferOffer[]> {
  return invokeCollaboration("collaboration_transfer_offers", parseTransferOffers);
}

/** Accepts or declines a received ownership offer and sends the answer to the owner. An acceptance names this desktop as the one that takes the space. */
export function answerTransferOffer(offerId: string, accept: boolean): Promise<void> {
  return invokeCollaborationChange("collaboration_answer_transfer", () => undefined, {
    request: { offerId, accept },
  });
}

/** Withdraws an open ownership offer this device sent; a later answer to it is ignored. Refused with `refused` once the offer was accepted. */
export function withdrawTransferOffer(offerId: string): Promise<void> {
  return invokeCollaborationChange("collaboration_withdraw_transfer", () => undefined, {
    request: { offerId },
  });
}

export const PRIVATE_CONVERSATION_KINDS = ["channel", "direct"] as const;
/** A private channel with its chosen members, or a direct conversation with one other person. */
export type PrivateConversationKind = (typeof PRIVATE_CONVERSATION_KINDS)[number];

export const PRIVATE_CONVERSATION_STATES = ["held", "pending", "active"] as const;
/** `held` while the rows wait on this device for their space, `pending` while the founding waits for its bind, `active` once founded. */
export type PrivateConversationState = (typeof PRIVATE_CONVERSATION_STATES)[number];

export const NOT_ADDED_REASONS = ["held", "founding", "refused", "not_member"] as const;
/** Why a person is not admitted yet: the conversation is still held on this device, the space waits for its bind, the anchor refused the admission, or the person left the project. */
export type NotAddedReason = (typeof NOT_ADDED_REASONS)[number];

/** Most private conversations one project list returns, matching the Rust bound. */
export const MAX_LISTED_PRIVATE_CONVERSATIONS = 256;
/**
 * Most people a phone start of a private channel lists besides the person, matching the Rust bound: as many as fit
 * the one record that carries the start. A private channel created on a desktop lists any number of project members.
 */
export const MAX_PRIVATE_START_MEMBERS = 198;

/** One person of a private conversation besides the reader. */
export interface PrivatePerson {
  personKey: string;
  /** The contact or member directory name, null when neither names the person. */
  name: string | null;
  /** Whether the person is admitted; false while their admission waits for the setup to finish. */
  admitted: boolean;
}

/** One private channel or direct conversation of a shared project. */
export interface PrivateConversation {
  kind: PrivateConversationKind;
  conversationId: string;
  /** The channel, null for a direct conversation. */
  channelId: string | null;
  /** The channel name, null for a direct conversation. */
  name: string | null;
  state: PrivateConversationState;
  /** Whether the reader created it, so only they finish or discard its setup. */
  createdBySelf: boolean;
  /** The people it admits or waits to admit besides the reader. */
  people: PrivatePerson[];
  /** Root messages others posted past the reader's own read cursor. */
  unreadCount: number;
  /** Whether it is a direct conversation whose other person is no longer in the project, which leaves it read only. */
  partnerLeft: boolean;
}

/** Which device founds a private conversation started here: this computer, or one of the person's enrolled computers. */
export const PRIVATE_START_ROUTES = ["here", "enrolled_desktop"] as const;
export type PrivateStartRoute = (typeof PRIVATE_START_ROUTES)[number];

/** Why an enrolled computer did not found a start: it holds no person key, no permission, no shared project, an invalid request, or another failure. */
export const PRIVATE_START_FAILURES = ["key_unavailable", "not_permitted", "not_shared", "invalid", "failed"] as const;
export type PrivateStartFailure = (typeof PRIVATE_START_FAILURES)[number];

/** A private conversation this person started from a phone whose conversation has not reached this device yet. */
export interface PrivateStart {
  startId: string;
  kind: PrivateConversationKind;
  /** The channel name, null for a direct conversation. */
  name: string | null;
  /** The people it admits besides the reader. */
  people: PrivatePerson[];
  /** Whether an enrolled computer created it and the conversation is on its way to this device. */
  founded: boolean;
  /** Why the enrolled computer did not found it, null while it is starting or once founded. */
  failure: PrivateStartFailure | null;
}

/** What starting a private conversation answered: the direct conversation already here, or a start an enrolled computer founds. */
export type PrivateStartAnswer =
  | { kind: "opened"; conversationId: string }
  | { kind: "starting"; startId: string };

/** The private conversations of a project and whether this device can start one. */
export interface PrivateConversations {
  /** Whether the project belongs to an active shared space, without which nothing is private to anyone. */
  projectShared: boolean;
  /** Why this device cannot start a private conversation in the project, null when it can. */
  block: ShareBlock | null;
  conversations: PrivateConversation[];
  /** Which device founds a conversation started here, null when this device cannot start one. */
  route: PrivateStartRoute | null;
  /** This person's starts whose conversation has not reached this device, oldest first. */
  starts: PrivateStart[];
}

/** A person a setup step did not admit, with the reason. */
export interface NotAdded {
  personKey: string;
  reason: NotAddedReason;
}

/** Where a private conversation's setup stands after a step. */
export interface PrivateSettled {
  conversationId: string;
  state: PrivateConversationState;
  /** Each person not admitted yet; finishing the setup retries the ones the anchor refused. */
  notAdded: NotAdded[];
  /** Why the step stopped short after the conversation was kept, shown once next to Finish setting up. */
  stopped: CollaborationErrorCode | null;
}

function readPrivatePerson(value: unknown, label: string): PrivatePerson {
  const record = readRecord(value, label);
  return {
    personKey: readString(record.personKey, `${label}.personKey`),
    name: readNullable(record.name, `${label}.name`, readString),
    admitted: readBoolean(record.admitted, `${label}.admitted`),
  };
}

function readPrivateConversation(value: unknown, label: string): PrivateConversation {
  const record = readRecord(value, label);
  const conversation: PrivateConversation = {
    kind: readEnum(record.kind, PRIVATE_CONVERSATION_KINDS, `${label}.kind`),
    conversationId: readIdentifier(record.conversationId, `${label}.conversationId`),
    channelId: readNullable(record.channelId, `${label}.channelId`, readIdentifier),
    name: readNullable(record.name, `${label}.name`, readString),
    state: readEnum(record.state, PRIVATE_CONVERSATION_STATES, `${label}.state`),
    createdBySelf: readBoolean(record.createdBySelf, `${label}.createdBySelf`),
    people: readArray(record.people, `${label}.people`, readPrivatePerson),
    unreadCount: readNonNegativeSafeInteger(record.unreadCount, `${label}.unreadCount`),
    partnerLeft: readBoolean(record.partnerLeft, `${label}.partnerLeft`),
  };
  if ((conversation.kind === "channel") !== (conversation.channelId !== null)) {
    throw new Error(`${label}.channelId must be set exactly for a channel`);
  }
  return conversation;
}

/** The lowercase hex of a 16-byte start id. */
const START_ID = /^[0-9a-f]{32}$/;

function readStartId(value: unknown, label: string): string {
  const id = readString(value, label);
  if (!START_ID.test(id)) throw new Error(`${label} must be a start id`);
  return id;
}

function readPrivateStart(value: unknown, label: string): PrivateStart {
  const record = readRecord(value, label);
  const start: PrivateStart = {
    startId: readStartId(record.startId, `${label}.startId`),
    kind: readEnum(record.kind, PRIVATE_CONVERSATION_KINDS, `${label}.kind`),
    name: readNullable(record.name, `${label}.name`, readString),
    people: readArray(record.people, `${label}.people`, readPrivatePerson),
    founded: readBoolean(record.founded, `${label}.founded`),
    failure: readNullable(record.failure, `${label}.failure`, (item, itemLabel) => readEnum(item, PRIVATE_START_FAILURES, itemLabel)),
  };
  if ((start.kind === "channel") !== (start.name !== null)) throw new Error(`${label}.name must be set exactly for a channel`);
  if (start.founded && start.failure !== null) throw new Error(`${label}.failure must be null once founded`);
  if (start.kind === "direct" && start.people.length !== 1) throw new Error(`${label}.people must name the other person`);
  if (start.people.length > MAX_PRIVATE_START_MEMBERS) {
    throw new Error(`${label}.people lists at most ${MAX_PRIVATE_START_MEMBERS} people`);
  }
  return start;
}

/** Reads the private conversations of a project. */
export function parsePrivateConversations(value: unknown): PrivateConversations {
  const record = readRecord(value, "private conversations");
  const conversations = readArray(record.conversations, "private conversations.conversations", readPrivateConversation);
  if (conversations.length > MAX_LISTED_PRIVATE_CONVERSATIONS) {
    throw new Error(`private conversations list at most ${MAX_LISTED_PRIVATE_CONVERSATIONS} conversations`);
  }
  return {
    projectShared: readBoolean(record.projectShared, "private conversations.projectShared"),
    block: readNullable(record.block, "private conversations.block", (item, label) => readEnum(item, SHARE_BLOCKS, label)),
    conversations,
    route: readNullable(record.route, "private conversations.route", (item, label) => readEnum(item, PRIVATE_START_ROUTES, label)),
    starts: readArray(record.starts, "private conversations.starts", readPrivateStart),
  };
}

function readNotAdded(value: unknown, label: string): NotAdded {
  const record = readRecord(value, label);
  return {
    personKey: readString(record.personKey, `${label}.personKey`),
    reason: readEnum(record.reason, NOT_ADDED_REASONS, `${label}.reason`),
  };
}

/** Reads where a private conversation's setup stands from the fields of `record`, naming them under `label`. */
export function readPrivateSettled(record: Record<string, unknown>, label: string): PrivateSettled {
  const notAdded = readArray(record.notAdded, `${label}.notAdded`, readNotAdded);
  return {
    conversationId: readIdentifier(record.conversationId, `${label}.conversationId`),
    state: readEnum(record.state, PRIVATE_CONVERSATION_STATES, `${label}.state`),
    notAdded,
    stopped: readNullable(record.stopped, `${label}.stopped`, (item, itemLabel) =>
      readEnum(readRecord(item, itemLabel).code, COLLABORATION_ERROR_CODES, `${itemLabel}.code`)),
  };
}

/** Reads where a private conversation's setup stands after a step. */
export function parsePrivateSettled(value: unknown): PrivateSettled {
  return readPrivateSettled(readRecord(value, "private setup"), "private setup");
}

/** The private channels and direct conversations of a project this person reads, with whether this device can start one. */
export function listPrivateConversations(projectId: string): Promise<PrivateConversations> {
  return invokeCollaboration("collaboration_private_conversations", parsePrivateConversations, { request: { projectId } });
}

/**
 * Makes an open channel of a shared project private to the project members `memberKeys` lists and the person. Only the
 * project's owner can, on the desktop that shared the project, or the channel's owner when it was private before; people
 * it can't admit yet come back in `notAdded`.
 */
export function makeChannelPrivate(projectId: string, channelId: string, memberKeys: readonly string[]): Promise<PrivateSettled> {
  return invokeCollaborationChange("collaboration_make_channel_private", parsePrivateSettled, {
    request: { projectId, channelId, memberKeys: [...memberKeys] },
  });
}

/**
 * Opens a private channel to everyone in its project, with everything written in it, for an admin of the channel.
 *
 * @returns Whether the channel is open now. False when the change waits for the computer that anchors the channel.
 */
export function makeChannelOpen(projectId: string, channelId: string): Promise<boolean> {
  return invokeCollaborationChange(
    "collaboration_make_channel_open",
    (value) => readBoolean(readRecord(value, "opened channel").opened, "opened channel.opened"),
    { request: { projectId, channelId } },
  );
}

/** Opens the direct conversation with one project member, creating it when neither person has, and retries an admission that did not go through. */
export function openDirectConversation(projectId: string, personKey: string): Promise<PrivateSettled> {
  return invokeCollaborationChange("collaboration_open_direct_conversation", parsePrivateSettled, {
    request: { projectId, personKey },
  });
}

/** Finishes setting up a private conversation this person created: founds its space when it is held and admits each person still waiting. */
export function finishPrivateConversation(projectId: string, conversationId: string): Promise<PrivateSettled> {
  return invokeCollaborationChange("collaboration_finish_private_conversation", parsePrivateSettled, {
    request: { projectId, conversationId },
  });
}

/** Deletes a private conversation this person created whose founding did not finish, so nothing of it ever leaves this device. */
export function discardPrivateConversation(projectId: string, conversationId: string): Promise<void> {
  return invokeCollaborationChange("collaboration_discard_private_conversation", () => undefined, {
    request: { projectId, conversationId },
  });
}

/** Reads what starting a private conversation answered. */
export function parsePrivateStartAnswer(value: unknown): PrivateStartAnswer {
  const record = readRecord(value, "private start");
  const kind = readEnum(record.kind, ["opened", "starting"] as const, "private start.kind");
  return kind === "opened"
    ? { kind, conversationId: readIdentifier(record.conversationId, "private start.conversationId") }
    : { kind, startId: readStartId(record.startId, "private start.startId") };
}

/**
 * Asks one of this person's enrolled computers to open the direct conversation with a project member, answering the
 * conversation itself when it already reached this device. Used where the list's `route` is `enrolled_desktop`.
 */
export function startDirectConversation(projectId: string, personKey: string): Promise<PrivateStartAnswer> {
  return invokeCollaborationChange("collaboration_start_direct_conversation", parsePrivateStartAnswer, {
    request: { projectId, personKey },
  });
}

/** Asks one of this person's enrolled computers to create a private channel that admits the project members it lists. */
export function startPrivateChannel(
  projectId: string,
  name: string,
  topic: string,
  memberKeys: readonly string[],
): Promise<PrivateStartAnswer> {
  return invokeCollaborationChange("collaboration_start_private_channel", parsePrivateStartAnswer, {
    request: { projectId, name, topic, memberKeys: [...memberKeys] },
  });
}

/** Records a failed start again, naming an enrolled computer that can act on it, and discards the failed one. */
export function retryPrivateStart(projectId: string, startId: string): Promise<PrivateStartAnswer> {
  return invokeCollaborationChange("collaboration_retry_private_start", parsePrivateStartAnswer, {
    request: { projectId, startId },
  });
}

/** Discards a start that is still waiting or that failed, so no enrolled computer founds it. */
export function discardPrivateStart(projectId: string, startId: string): Promise<void> {
  return invokeCollaborationChange("collaboration_discard_private_start", () => undefined, {
    request: { projectId, startId },
  });
}
