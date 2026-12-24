import type {
  AccessLevel,
  CollaborationCapability,
  ScopeAccess,
  ScopeInvitation,
  ScopeMember,
} from "$lib/api/collaboration";
import { Temporal } from "@js-temporal/polyfill";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { DEFAULT_INVITE_LEVEL, GRANTABLE_ACCESS_LEVELS, capabilitiesForLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";
import { NO_REQUESTED_CHANGES, memberWithAccess, type RequestedChange, type RequestedChanges } from "./requested-changes";

/**
 * How a person appears in the access list, in display order: the owner, people added here, invitations waiting to be
 * accepted, people who reach the scope through its parent, and people whose access ended.
 */
export const ACCESS_ROW_KINDS = ["owner", "direct", "pending", "invited", "inherited", "expired"] as const;
export type AccessRowKind = (typeof ACCESS_ROW_KINDS)[number];

/**
 * Whether the owner may offer ownership to this person: `needsFullAccess` shows the action disabled with its reason,
 * because a control the viewer could reach after one change is disabled, not hidden.
 */
export type TransferAvailability = "none" | "ready" | "needsFullAccess";

/** What the viewer may do with one row. Each flag is also enforced in Rust; this is presentation only. */
export interface AccessRowActions {
  setLevel: boolean;
  setEndDate: boolean;
  /** Removes another person, or the viewer's own access, which a person may always do. */
  remove: boolean;
  /** Withdraws an invitation that was not accepted yet. */
  withdraw: boolean;
  /** Gives an expired person access again by picking a new end date. */
  restore: boolean;
  transfer: TransferAvailability;
}

export interface AccessRow {
  /** Stable list key; an invitation row and a member row of one person never share it. */
  key: string;
  kind: AccessRowKind;
  personKey: string;
  /** Absent for a person no source names, so the dialog supplies the localized text. */
  name: string | null;
  hue: number;
  isSelf: boolean;
  /** Absent for a custom capability set, a pending invitation, or an inactive member. */
  level: AccessLevel | null;
  capabilities: readonly CollaborationCapability[];
  accessEndsAt: UtcTimestamp | null;
  /** When an invitation row stops working; null for members and for an invitation without a shown expiry. */
  expiresAt: UtcTimestamp | null;
  /** Title of the parent space an inherited person comes through; null when unknown or not inherited. */
  parentTitle: string | null;
  /** How many private channels of the project the person started, as the viewer may know it; 0 otherwise. */
  foundedPrivateChannels: number;
  /** Set for an invitation row. */
  invitationId: string | null;
  /**
   * A change the viewer asked for that the space's anchor has not applied yet: the row already shows a new access, or
   * the person is on the way out. Null when nothing waits.
   */
  waiting: RequestedChange["kind"] | null;
  actions: AccessRowActions;
}

/** What the viewer may do with the scope as a whole, and the rows to show. */
export interface AccessView {
  rows: AccessRow[];
  /** Whether someone besides the viewer has access, is joining, or is invited. */
  sharedWithOthers: boolean;
  /** Whether the invite field works: on a shared scope for people who may invite, and on a private one, whose first invite shares it. */
  canInvite: boolean;
  canManageMembers: boolean;
  /** Whether the viewer owns the share and someone was given access here, so there is something to stop. */
  canStopSharing: boolean;
  /** Shown, read-only, for a shared child space: who can open it is fixed when it is founded. */
  showGeneralAccess: boolean;
  restricted: boolean;
  /**
   * Whether this device may send invitations, stop the share, and offer ownership: it anchors the scope, or the scope
   * is private and this device becomes its anchor by sharing it.
   */
  anchoredHere: boolean;
  /** Whether the scope hangs from a parent space. */
  isChild: boolean;
  /** Title of the parent space, when some inherited person names it. */
  parentTitle: string | null;
  /** Levels the viewer may grant: none above their own access. */
  grantableLevels: readonly GrantableAccessLevel[];
  /** When the viewer's own access ends; nothing they grant may outlast it. */
  ownAccessEndsAt: UtcTimestamp | null;
  /** Whether the viewer may offer ownership to someone else. */
  canTransfer: boolean;
}

const NO_ACTIONS: AccessRowActions = {
  setLevel: false,
  setEndDate: false,
  remove: false,
  withdraw: false,
  restore: false,
  transfer: "none",
};

/**
 * Whether a member change asked for here still waits for another computer: the scope's anchor applies it, so it waits
 * while that computer is off. On the anchor itself a change applies within the pass and needs no word.
 *
 * @param view The access view, built with the changes asked for.
 * @returns True while some row shows a change the anchor elsewhere has not applied.
 */
export function memberChangesWait(view: AccessView): boolean {
  return !view.anchoredHere && view.rows.some((row) => row.waiting !== null);
}

/**
 * The row without any change it could offer, for a platform that only shows who has access.
 *
 * @param row The row to show.
 * @returns The same row with every action off.
 */
export function readOnlyRow(row: AccessRow): AccessRow {
  return { ...row, actions: NO_ACTIONS };
}

/** The levels whose capabilities the viewer holds in full; the owner may grant every level. */
export function grantableLevelsFor(access: ScopeAccess): GrantableAccessLevel[] {
  if (access.sharing === "private") return [...GRANTABLE_ACCESS_LEVELS];
  return GRANTABLE_ACCESS_LEVELS.filter(
    (level) => access.isOwner || capabilitiesForLevel(level).every((capability) => access.ownCapabilities.includes(capability)),
  );
}

/**
 * The level an invite made without choosing one offers: the default level, or the highest level below it the viewer
 * may grant, or the lowest level the viewer may grant when none is below it.
 *
 * @param grantable The levels the viewer may grant, lowest first.
 * @returns The level to invite at, `null` when the viewer may grant none.
 */
export function inviteLevelFor(grantable: readonly GrantableAccessLevel[]): GrantableAccessLevel | null {
  if (grantable.includes(DEFAULT_INVITE_LEVEL)) return DEFAULT_INVITE_LEVEL;
  const ceiling = GRANTABLE_ACCESS_LEVELS.indexOf(DEFAULT_INVITE_LEVEL);
  const below = grantable.filter((level) => GRANTABLE_ACCESS_LEVELS.indexOf(level) < ceiling);
  return below.at(-1) ?? grantable[0] ?? null;
}

/**
 * The end instant to send for something the viewer grants: the requested end, but never later than the viewer's own
 * end. No requested end becomes the viewer's own end.
 */
export function clampEndsAt(requested: UtcTimestamp | null, ownEndsAt: UtcTimestamp | null): UtcTimestamp | null {
  if (ownEndsAt === null) return requested;
  if (requested === null) return ownEndsAt;
  return Temporal.Instant.compare(requested, ownEndsAt) > 0 ? ownEndsAt : requested;
}

function holds(access: ScopeAccess, capability: CollaborationCapability): boolean {
  return access.isOwner || access.ownCapabilities.includes(capability);
}

function memberKind(member: ScopeMember): AccessRowKind {
  if (member.source === "owner") return "owner";
  if (member.status === "pending") return "pending";
  if (member.status === "expired") return "expired";
  return member.source === "inherited" ? "inherited" : "direct";
}

function transferFor(member: ScopeMember, kind: AccessRowKind, canTransfer: boolean): TransferAvailability {
  if (!canTransfer || kind !== "direct") return "none";
  return member.level === "full_access" ? "ready" : "needsFullAccess";
}

function memberActions(member: ScopeMember, kind: AccessRowKind, canManage: boolean, canTransfer: boolean): AccessRowActions {
  if (kind === "owner" || kind === "inherited") return NO_ACTIONS;
  if (member.isSelf) return { ...NO_ACTIONS, remove: true };
  if (!canManage) return NO_ACTIONS;
  const active = kind === "direct";
  return {
    setLevel: active,
    setEndDate: active,
    remove: true,
    withdraw: false,
    restore: kind === "expired",
    transfer: transferFor(member, kind, canTransfer),
  };
}

function memberRow(read: ScopeMember, canManage: boolean, canTransfer: boolean, requested: RequestedChange | undefined, nowMs: number): AccessRow {
  const member = requested?.kind === "access" ? memberWithAccess(read, requested, nowMs) : read;
  const kind = memberKind(member);
  return {
    key: `member:${member.personKey}`,
    kind,
    personKey: member.personKey,
    name: member.name,
    hue: member.hue,
    isSelf: member.isSelf,
    level: member.level,
    capabilities: member.capabilities,
    accessEndsAt: member.accessEndsAt,
    expiresAt: null,
    parentTitle: kind === "inherited" ? member.parentTitle : null,
    foundedPrivateChannels: member.foundedPrivateChannels,
    invitationId: null,
    waiting: requested?.kind ?? null,
    actions: requested?.kind === "remove" ? NO_ACTIONS : memberActions(member, kind, canManage, canTransfer),
  };
}

function invitationRow(invitation: ScopeInvitation, canInvite: boolean): AccessRow {
  return {
    key: `invitation:${invitation.id}`,
    kind: "invited",
    personKey: invitation.inviteeKey,
    name: invitation.name,
    hue: invitation.hue,
    isSelf: false,
    level: null,
    capabilities: invitation.capabilities,
    accessEndsAt: null,
    expiresAt: invitation.expiresAt,
    parentTitle: null,
    foundedPrivateChannels: 0,
    invitationId: invitation.id,
    waiting: null,
    actions: { ...NO_ACTIONS, withdraw: canInvite },
  };
}

/**
 * The rows and permissions the dialog shows for a scope. Removed people are omitted. An invitation that is not
 * pending, or whose person already appears as a member, is omitted so nobody is listed twice. Within a kind the
 * order the backend returns is kept. A member with a `requested` change shows it as if applied and says it waits; a
 * person on the way out offers no further change.
 *
 * @param access The access list as read.
 * @param requested The member changes asked for that the list may not reflect yet.
 * @param nowMs The current time in Unix milliseconds, which decides whether a restored member is active again.
 */
export function buildAccessView(access: ScopeAccess, requested: RequestedChanges = NO_REQUESTED_CHANGES, nowMs: number = Date.now()): AccessView {
  const shared = access.sharing === "shared";
  const isPrivate = access.sharing === "private";
  const canManageMembers = holds(access, "manage_members");
  const mayInvite = canManageMembers || holds(access, "invite");
  const canTransfer = access.isOwner && shared;
  const memberKeys = new Set(access.members.map((member) => member.personKey));
  const rows = [
    ...access.members.filter((member) => member.status !== "removed").map((member) => memberRow(member, canManageMembers, canTransfer, requested[member.personKey], nowMs)),
    ...access.invitations
      .filter((invitation) => invitation.state === "pending" && !memberKeys.has(invitation.inviteeKey))
      .map((invitation) => invitationRow(invitation, mayInvite)),
  ].sort((left, right) => ACCESS_ROW_KINDS.indexOf(left.kind) - ACCESS_ROW_KINDS.indexOf(right.kind));
  const others = rows.filter((row) => !row.isSelf);
  const self = access.members.find((member) => member.isSelf && member.status === "active");
  return {
    rows,
    sharedWithOthers: shared && others.length > 0,
    canInvite: isPrivate || (shared && mayInvite),
    canManageMembers,
    canStopSharing: shared && access.isOwner && others.some((row) => row.kind !== "inherited"),
    showGeneralAccess: shared && access.isChild,
    restricted: access.restricted,
    anchoredHere: isPrivate || access.anchoredHere,
    isChild: access.isChild,
    parentTitle: rows.find((row) => row.kind === "inherited" && row.parentTitle !== null)?.parentTitle ?? null,
    grantableLevels: grantableLevelsFor(access),
    ownAccessEndsAt: access.isOwner ? null : (self?.accessEndsAt ?? null),
    canTransfer,
  };
}

/** Contact keys that already hold a row, so the picker offers only people who can still be invited. */
export function listedPersonKeys(view: AccessView): ReadonlySet<string> {
  return new Set(view.rows.map((row) => row.personKey));
}

/** How a members page groups people: who can open the item, who was asked and has not joined yet, and whose access ended. */
export const ACCESS_GROUP_KINDS = ["active", "waiting", "ended"] as const;
export type AccessGroupKind = (typeof ACCESS_GROUP_KINDS)[number];

const GROUP_OF_ROW: Record<AccessRowKind, AccessGroupKind> = {
  owner: "active",
  direct: "active",
  inherited: "active",
  pending: "waiting",
  invited: "waiting",
  expired: "ended",
};

export interface AccessGroup {
  kind: AccessGroupKind;
  rows: AccessRow[];
}

/** The rows in their groups, in group order and keeping the list's order inside each; empty groups are left out. */
export function groupAccessRows(rows: readonly AccessRow[]): AccessGroup[] {
  return ACCESS_GROUP_KINDS.map((kind) => ({ kind, rows: rows.filter((row) => GROUP_OF_ROW[row.kind] === kind) }))
    .filter((group) => group.rows.length > 0);
}

/** A person who reaches items inside a project without being one of its members. */
export interface GuestRow {
  personKey: string;
  /** Null when no source names the person, so the page supplies the localized text. */
  name: string | null;
  hue: number;
  isSelf: boolean;
  /** Titles of the items the person reaches, in the order the project lists them. */
  items: string[];
}

/** An item inside a project that was shared on its own, with its access as read. */
export interface GuestSource {
  title: string;
  access: ScopeAccess;
}

/**
 * The guests of a project: everyone with active access to an item inside it, shared on its own, who holds no access
 * to the project itself. A person the project lists in any state other than removed is a member, not a guest. Each
 * guest appears once, in the order first met, with every item they reach.
 */
export function projectGuests(project: ScopeAccess, sources: readonly GuestSource[]): GuestRow[] {
  const members = new Set(project.members.filter((member) => member.status !== "removed").map((member) => member.personKey));
  const guests = new Map<string, GuestRow>();
  for (const source of sources) {
    for (const member of source.access.members) {
      if (member.status !== "active" || members.has(member.personKey)) continue;
      const guest = guests.get(member.personKey);
      if (guest === undefined) {
        guests.set(member.personKey, { personKey: member.personKey, name: member.name, hue: member.hue, isSelf: member.isSelf, items: [source.title] });
      } else if (!guest.items.includes(source.title)) {
        guest.items.push(source.title);
      }
    }
  }
  return [...guests.values()];
}
