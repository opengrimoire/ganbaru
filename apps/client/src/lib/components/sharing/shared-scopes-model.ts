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

/**
 * The guard's answer. `unknown` means no current list is known (none landed yet, or the last read failed), so a write
 * control stays disabled and offers the list's retry rather than a refusal reason.
 */
export type CapabilityAnswer =
  | { state: "allowed" }
  | { state: "refused"; reason: CapabilityRefusal }
  | { state: "unknown" };

/** An item's scope followed by its ancestors' scopes, nearest first: a task then its project, a page then its parent pages, folders, and project. */
export type ScopeChain = readonly [ScopeRef, ...ScopeRef[]];

const ALLOWED: CapabilityAnswer = { state: "allowed" };
const UNKNOWN: CapabilityAnswer = { state: "unknown" };

/**
 * Whether this person may use `capability` on the item `chain` names, given the shared roots `index`, or null when no
 * current list is known, which fails closed. The nearest shared root in the chain decides; an item below a shared
 * root can't be shared on its own, so there is at most one. A chain without a shared root is the person's own, so
 * every action is allowed. A root still finishing its share is refused, since nobody's access is settled yet.
 *
 * The Notes editor reads it to open a shared page read-only without `edit_notes`, with comments only under
 * `comment`; other controls use it to disable a write with its reason. The backend stays the authority either way.
 */
export function can(index: SharedScopeIndex | null, chain: ScopeChain, capability: CollaborationCapability): CapabilityAnswer {
  if (index === null) return UNKNOWN;
  let root: SharedScope | null = null;
  for (const scope of chain) {
    root = sharedScopeOf(index, scope);
    if (root !== null) break;
  }
  if (root === null) return ALLOWED;
  if (root.sharing === "pending") return { state: "refused", reason: "pending" };
  switch (root.ownStatus) {
    case null:
    case "pending":
      return { state: "refused", reason: "not_member" };
    case "expired":
      return { state: "refused", reason: "expired" };
    case "removed":
      return { state: "refused", reason: "removed" };
    case "active":
      return root.ownCapabilities.includes(capability) ? ALLOWED : { state: "refused", reason: "not_granted" };
  }
}

/** What a row's shared badge shows: whether the person shares the root or joined it, and how many others hold access. */
export interface SharedBadge {
  owned: boolean;
  otherPeople: number;
  /** Whether the share is still finishing. */
  pending: boolean;
}

/**
 * The badge of a row, or null for a private root, a root the person no longer holds access to, and an own root nobody
 * else has access to, such as one whose sharing stopped.
 */
export function sharedBadge(index: SharedScopeIndex, scope: ScopeRef): SharedBadge | null {
  const root = sharedScopeOf(index, scope);
  if (root === null || root.ownStatus === "removed") return null;
  if (root.isOwner && root.otherPeople === 0 && root.sharing !== "pending") return null;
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
  /** Whether this device keeps the root without the project above it, so no project's sidebar holds it. */
  heldWithoutParent: boolean;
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
      heldWithoutParent: root.heldWithoutParent,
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
      heldWithoutParent: false,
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

/** A "Shared with me" row that names a root this device holds. */
export type HeldSharedWithMeRow = SharedWithMeRow & { rootKey: string };

/** Why a row only informs: it is still joining, its access ended, or no sidebar on this device can open it yet. */
export type SharedWithMeNote = "joining" | "ended" | "notOpenable";

/** How a sidebar shows a row: one it opens, or one that only informs with a short note. */
export type SharedWithMeEntry =
  | { action: "open"; row: HeldSharedWithMeRow }
  | { action: "inform"; row: SharedWithMeRow; note: SharedWithMeNote };

/**
 * Scopes the rows to one sidebar. `isHere` says whether the sidebar lists the root now, such as a page of the open
 * project. A joined root listed here opens; a root held without its project belongs to no project, so only the one
 * sidebar where `listsHeldWithoutParent` is true lists it, opening it when `isHere` accepts it and informing otherwise;
 * any other root belongs to another sidebar (another project, or one that is archived, trashed, or still loading) and
 * is left out, so no row looks tappable and does nothing. Joining rows hold nothing yet, and an ended root may no
 * longer exist on this device, so both inform in every sidebar of their kind, apart from ended roots held without
 * their parent, which stay in their one sidebar.
 */
export function sharedWithMeEntries(
  rows: readonly SharedWithMeRow[],
  isHere: (row: HeldSharedWithMeRow) => boolean,
  listsHeldWithoutParent = true,
): SharedWithMeEntry[] {
  const entries: SharedWithMeEntry[] = [];
  for (const row of rows) {
    if (row.heldWithoutParent && !listsHeldWithoutParent) continue;
    if (row.rootKey === null) {
      entries.push({ action: "inform", row, note: "joining" });
      continue;
    }
    if (row.status === "ended") {
      entries.push({ action: "inform", row, note: "ended" });
      continue;
    }
    const held: HeldSharedWithMeRow = { ...row, rootKey: row.rootKey };
    const here = isHere(held);
    if (!here && !row.heldWithoutParent) continue;
    if (here) entries.push({ action: "open", row: held });
    else entries.push({ action: "inform", row, note: "notOpenable" });
  }
  return entries;
}

/**
 * Whether the Notes home of `projectId` lists shared pages held without their project. Notes homes are always scoped to
 * a project, so these pages show only in the home of the first project in sidebar order, or in the unscoped home when
 * the vault has no projects, never once per project.
 */
export function listsSharedShells(projectId: string | null, firstSidebarProjectId: string | null): boolean {
  return projectId === firstSidebarProjectId;
}
