import type {
  CollaborationCapability,
  ReceivedInvitation,
  ScopeRef,
  SharedScope,
  SharedScopeKind,
} from "$lib/api/collaboration";

/**
 * Pure reads over the shared roots list: the shared badge of a row, the "Shared with me" section of a sidebar, and the
 * capability guard. Every function takes the list as the store holds it, so the same rules apply on desktop and phone.
 */

/** The shared roots indexed by kind and key. */
export type SharedScopeIndex = ReadonlyMap<string, SharedScope>;

function scopeKey(kind: SharedScopeKind, rootKey: string): string {
  return `${kind}:${rootKey}`;
}

/** Indexes the shared roots by kind and key. */
export function indexSharedScopes(roots: readonly SharedScope[]): SharedScopeIndex {
  return new Map(roots.map((root) => [scopeKey(root.kind, root.rootKey), root]));
}

/** The shared root `scope` names, or null when the root is private. */
export function sharedScopeOf(index: SharedScopeIndex, scope: ScopeRef): SharedScope | null {
  return index.get(scopeKey(scope.kind, scope.rootKey)) ?? null;
}

/** Why the guard refuses an action: sharing is finishing, access ended or was removed, the space does not list this person, or the level lacks it. */
export type CapabilityRefusal = "pending" | "expired" | "removed" | "not_member" | "not_granted";

export type CapabilityAnswer = { allowed: true } | { allowed: false; reason: CapabilityRefusal };

const ALLOWED: CapabilityAnswer = { allowed: true };

/**
 * Whether this person may use `capability` on the shared root `scope`. A private root is the person's own, so every
 * action is allowed. A root still finishing its share is refused, since nobody's access is settled yet. Callers pass
 * the root of the item, not a page or task inside it.
 */
export function can(index: SharedScopeIndex, scope: ScopeRef, capability: CollaborationCapability): CapabilityAnswer {
  const root = sharedScopeOf(index, scope);
  if (root === null) return ALLOWED;
  if (root.sharing === "pending") return { allowed: false, reason: "pending" };
  switch (root.ownStatus) {
    case null:
    case "pending":
      return { allowed: false, reason: "not_member" };
    case "expired":
      return { allowed: false, reason: "expired" };
    case "removed":
      return { allowed: false, reason: "removed" };
    case "active":
      return root.ownCapabilities.includes(capability) ? ALLOWED : { allowed: false, reason: "not_granted" };
  }
}

/** What a row's shared badge shows: whether the person shares the root or joined it, and how many others hold access. */
export interface SharedBadge {
  owned: boolean;
  otherPeople: number;
  /** Whether the share is still finishing. */
  pending: boolean;
}

/** The badge of a row, or null for a private root and for a root the person no longer holds access to. */
export function sharedBadge(index: SharedScopeIndex, scope: ScopeRef): SharedBadge | null {
  const root = sharedScopeOf(index, scope);
  if (root === null || root.ownStatus === "removed") return null;
  return { owned: root.isOwner, otherPeople: root.otherPeople, pending: root.sharing === "pending" };
}

/** Which sentence a badge's label uses: still finishing, joined from someone else, or shared by the person. */
export function sharedBadgeLabel(badge: SharedBadge): "finishing" | "sharedWithYou" | "sharedByYou" {
  if (badge.pending) return "finishing";
  return badge.owned ? "sharedByYou" : "sharedWithYou";
}

/** How a "Shared with me" row reads: joined with access, joined with access that ended, or still joining. */
export type SharedWithMeStatus = "joined" | "ended" | "joining";

export interface SharedWithMeRow {
  /** Stable row key across reads. */
  key: string;
  kind: SharedScopeKind;
  /** Null while the root is still joining, since nothing is held yet to open. */
  rootKey: string | null;
  /** Null when the vault does not hold a title, so the surface supplies its own. */
  title: string | null;
  /** The ancestor the owners show above a root held without its project. */
  contextTitle: string | null;
  status: SharedWithMeStatus;
}

/** Roots another person shares with this person, for one sidebar. A removed person no longer sees the root. */
function joinedRows(roots: readonly SharedScope[], kinds: readonly SharedScopeKind[]): SharedWithMeRow[] {
  const rows: SharedWithMeRow[] = [];
  for (const root of roots) {
    if (root.isOwner || !kinds.includes(root.kind) || root.sharing !== "shared") continue;
    if (root.ownStatus !== "active" && root.ownStatus !== "expired") continue;
    rows.push({
      key: `root:${scopeKey(root.kind, root.rootKey)}`,
      kind: root.kind,
      rootKey: root.rootKey,
      title: root.title,
      contextTitle: root.contextTitle,
      status: root.ownStatus === "active" ? "joined" : "ended",
    });
  }
  return rows;
}

/** Invitations the person accepted that are still joining, for one sidebar. */
function joiningRows(invitations: readonly ReceivedInvitation[], kinds: readonly SharedScopeKind[]): SharedWithMeRow[] {
  const rows: SharedWithMeRow[] = [];
  for (const invitation of invitations) {
    if (invitation.scopeKind === null || !kinds.includes(invitation.scopeKind)) continue;
    if (invitation.state !== "accepted" || invitation.join?.status !== "waiting") continue;
    rows.push({
      key: `joining:${invitation.id}`,
      kind: invitation.scopeKind,
      rootKey: null,
      title: invitation.title,
      contextTitle: null,
      status: "joining",
    });
  }
  return rows;
}

/**
 * The "Shared with me" rows of a sidebar showing `kinds`: roots others share with this person, then the invitations
 * still joining. Empty when there is nothing, so the sidebar shows no heading.
 */
export function sharedWithMe(
  roots: readonly SharedScope[],
  invitations: readonly ReceivedInvitation[],
  kinds: readonly SharedScopeKind[],
): SharedWithMeRow[] {
  return [...joinedRows(roots, kinds), ...joiningRows(invitations, kinds)];
}
