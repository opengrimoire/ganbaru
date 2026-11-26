import type {
  AccessLevel,
  CollaborationCapability,
  ScopeAccess,
  ScopeInvitation,
  ScopeMember,
} from "$lib/api/collaboration";
import { Temporal } from "@js-temporal/polyfill";
import type { UtcTimestamp } from "$lib/chat/contracts";
import { GRANTABLE_ACCESS_LEVELS, capabilitiesForLevel, type GrantableAccessLevel } from "$lib/components/contacts/model";

/**
 * How a person appears in the access list, in display order: the owner, people added here, invitations waiting to be
 * accepted, people who reach the scope through its parent, and people whose access ended.
 */
export const ACCESS_ROW_KINDS = ["owner", "direct", "pending", "invited", "inherited", "expired"] as const;
export type AccessRowKind = (typeof ACCESS_ROW_KINDS)[number];

/** What the viewer may do with one row. Each flag is also enforced in Rust; this is presentation only. */
export interface AccessRowActions {
  setLevel: boolean;
  setEndDate: boolean;
  /** Removes another person, or the viewer's own access, which a person may always do. */
  remove: boolean;
  /** Withdraws an invitation that was not accepted yet. */
  withdraw: boolean;
  /** Offers ownership to this person; only the owner may, and only to someone with full access. */
  transfer: boolean;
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
  /** Title of the parent space an inherited person comes through; null when unknown or not inherited. */
  parentTitle: string | null;
  /** Set for an invitation row. */
  invitationId: string | null;
  actions: AccessRowActions;
}

/** What the viewer may do with the scope as a whole, and the rows to show. */
export interface AccessView {
  rows: AccessRow[];
  canInvite: boolean;
  canManageMembers: boolean;
  /** Whether the viewer may switch between inheriting and an explicit list of people. */
  canRestrict: boolean;
  canStopSharing: boolean;
  /** Shown only for a shared scope that reaches people through its parent or holds an explicit list instead. */
  showGeneralAccess: boolean;
  restricted: boolean;
  /** Whether this device anchors the scope; invitations, stopping the share, and ownership transfer need it. */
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

const NO_ACTIONS: AccessRowActions = { setLevel: false, setEndDate: false, remove: false, withdraw: false, transfer: false };

/** The levels whose capabilities the viewer holds in full; the owner may grant every level. */
export function grantableLevelsFor(access: ScopeAccess): GrantableAccessLevel[] {
  return GRANTABLE_ACCESS_LEVELS.filter(
    (level) => access.isOwner || capabilitiesForLevel(level).every((capability) => access.ownCapabilities.includes(capability)),
  );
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

function memberActions(member: ScopeMember, kind: AccessRowKind, canManage: boolean, canTransfer: boolean): AccessRowActions {
  if (kind === "owner" || kind === "inherited") return NO_ACTIONS;
  if (member.isSelf) return { ...NO_ACTIONS, remove: true };
  if (!canManage) return NO_ACTIONS;
  return {
    setLevel: kind !== "pending",
    setEndDate: kind !== "pending",
    remove: true,
    withdraw: false,
    transfer: canTransfer && kind === "direct" && member.level === "full_access",
  };
}

function memberRow(member: ScopeMember, canManage: boolean, canTransfer: boolean): AccessRow {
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
    parentTitle: kind === "inherited" ? member.parentTitle : null,
    invitationId: null,
    actions: memberActions(member, kind, canManage, canTransfer),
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
    parentTitle: null,
    invitationId: invitation.id,
    actions: { ...NO_ACTIONS, withdraw: canInvite },
  };
}

/**
 * The rows and permissions the dialog shows for a scope. Removed people are omitted. An invitation that is not
 * pending, or whose person already appears as a member, is omitted so nobody is listed twice. Within a kind the
 * order the backend returns is kept.
 */
export function buildAccessView(access: ScopeAccess): AccessView {
  const canManageMembers = holds(access, "manage_members");
  const canInvite = canManageMembers || holds(access, "invite");
  const canRestrict = holds(access, "manage_space");
  const canTransfer = access.isOwner;
  const memberKeys = new Set(access.members.map((member) => member.personKey));
  const rows = [
    ...access.members.filter((member) => member.status !== "removed").map((member) => memberRow(member, canManageMembers, canTransfer)),
    ...access.invitations
      .filter((invitation) => invitation.state === "pending" && !memberKeys.has(invitation.inviteeKey))
      .map((invitation) => invitationRow(invitation, canInvite)),
  ].sort((left, right) => ACCESS_ROW_KINDS.indexOf(left.kind) - ACCESS_ROW_KINDS.indexOf(right.kind));
  const shared = access.sharing === "shared";
  const self = access.members.find((member) => member.isSelf && member.status === "active");
  return {
    rows,
    canInvite: shared && canInvite,
    canManageMembers,
    canRestrict: shared && canRestrict,
    canStopSharing: shared && access.isOwner,
    showGeneralAccess: shared && (access.restricted || access.isChild || rows.some((row) => row.kind === "inherited")),
    restricted: access.restricted,
    anchoredHere: access.anchoredHere,
    isChild: access.isChild,
    parentTitle: rows.find((row) => row.kind === "inherited" && row.parentTitle !== null)?.parentTitle ?? null,
    grantableLevels: grantableLevelsFor(access),
    ownAccessEndsAt: access.isOwner ? null : (self?.accessEndsAt ?? null),
    canTransfer: canTransfer && shared,
  };
}

/** Contact keys that already hold a row, so the picker offers only people who can still be invited. */
export function listedPersonKeys(view: AccessView): ReadonlySet<string> {
  return new Set(view.rows.map((row) => row.personKey));
}
