import type {
  SyncAuthorityDevice,
  SyncAuthorityView,
  SyncLateChange,
  SyncLateKind,
  SyncOutboxEntry,
  SyncOutboxState,
  SyncProposalRejection,
  SyncRole,
  SyncState,
  SyncStatusView,
} from "$lib/api/sync";
import type { AppLocale } from "$lib/i18n/locales";
import { formatDateTime } from "$lib/i18n/formatters";
import type { Translate } from "$lib/i18n/translator.svelte";
import { formatSyncTime, syncDeviceGivenName, syncDeviceName } from "./status";

const DAY_MS = 24 * 60 * 60 * 1000;

/** How long changes may wait for the anchor before the interface suggests taking it over. */
export const SYNC_HANDOVER_SUGGESTION_MS = 30 * DAY_MS;

/** Kit code groups shown on one line of the code display and the saved file. */
export const SYNC_KIT_GROUPS_PER_LINE = 4;

/** Separator between groups in a kit code, as the native side formats it. */
const KIT_GROUP_SEPARATOR = "-";

/** Statuses in which the anchor answered recently enough to sequence a proposal soon. */
const ANCHOR_REACHABLE_STATES: readonly SyncState[] = ["idle", "syncing"];

/** A role or state badge of an enrolled device. */
export type SyncDeviceBadge = "anchor" | "admin" | "member" | "removed" | "quarantined";

/** What the authority controls may do on this device. */
export interface SyncAuthorityContext {
  authority: SyncAuthorityView;
  /** Role of this installation in the LAN topology, from the sync status. */
  statusRole: SyncRole | null;
  /** Whether this is the Android layout, where admin actions are never offered. */
  mobileLayout: boolean;
  /**
   * Since when no pass in this app run reached the anchor, in Unix milliseconds, or null while
   * it answers. From the sync status.
   */
  anchorUnreachableSinceMs: number | null;
}

/**
 * How this desktop may use a recovery kit: `propose` sends the promotion to a reachable anchor,
 * and `force` makes this desktop an admin and the anchor without the lost one.
 */
export type SyncKitUse = "propose" | "force";

/** The actions offered for one enrolled device. */
export interface SyncDeviceActions {
  remove: boolean;
  quarantine: boolean;
  lift: boolean;
  promote: boolean;
}

/**
 * Badges of an enrolled device: its role, or that it was removed, then whether it is the anchor
 * and whether this installation quarantined it.
 */
export function syncDeviceBadges(device: SyncAuthorityDevice): SyncDeviceBadge[] {
  const badges: SyncDeviceBadge[] = [device.removedRevision === null ? device.role : "removed"];
  if (device.anchor) badges.push("anchor");
  if (device.quarantined) badges.push("quarantined");
  return badges;
}

/** Labels a device badge. */
export function syncDeviceBadgeLabel(t: Translate, badge: SyncDeviceBadge): string {
  switch (badge) {
    case "anchor": return t("sync.authority.role.anchor");
    case "admin": return t("sync.authority.role.admin");
    case "member": return t("sync.authority.role.member");
    case "removed": return t("sync.authority.role.removed");
    case "quarantined": return t("sync.authority.role.quarantined");
  }
}

/** Whether this installation can sign admin proposals here: an admin desktop layout. */
function adminHere(context: SyncAuthorityContext): boolean {
  return !context.mobileLayout && context.authority.ownIsAdmin;
}

/** The enrolled entry of this device, if it is enrolled. */
export function syncOwnDevice(authority: SyncAuthorityView): SyncAuthorityDevice | null {
  return authority.devices.find((entry) => entry.device.ownDevice) ?? null;
}

/**
 * The actions offered for `device`.
 *
 * Quarantine is local to this installation, so any device may use it on another live device
 * that is not the anchor. Removal and promotion are admin proposals, so they need an admin
 * desktop and a space that is not frozen. The coordinator removes enrolled devices from its own
 * pairing record, so it proposes removal only for a server, and it is the only installation that
 * promotes, since it holds the admin keys sent at pairing. It never promotes the anchor, whose
 * role only the anchor, the printed kit, or a recovery key can change.
 */
export function syncDeviceActions(context: SyncAuthorityContext, device: SyncAuthorityDevice): SyncDeviceActions {
  const other = !device.device.ownDevice;
  const live = device.removedRevision === null;
  const proposing = adminHere(context) && !context.authority.frozen;
  return {
    remove:
      proposing
      && (context.statusRole !== "hub" || device.kind === "server")
      && other
      && live
      && !device.anchor,
    quarantine: other && live && !device.anchor && !device.quarantined,
    lift: other && device.quarantined,
    promote:
      proposing
      && context.statusRole === "hub"
      && other
      && live
      && !device.anchor
      && !device.quarantined
      && device.kind === "desktop"
      && device.role === "member",
  };
}

/**
 * Whether this installation deals with the anchor directly: an enrolled desktop, or a coordinator
 * whose anchor is a server, which it reaches like any other device.
 */
function reachesAnchorDirectly(context: SyncAuthorityContext): boolean {
  return context.statusRole === "client"
    || (context.statusRole === "hub" && context.authority.devices.some((entry) => entry.anchor && entry.kind === "server"));
}

/** Whether this is a desktop beside the anchor, enrolled and live, that does not hold it. */
function enrolledDesktopBesideAnchor(context: SyncAuthorityContext): boolean {
  const own = syncOwnDevice(context.authority);
  return !context.mobileLayout
    && reachesAnchorDirectly(context)
    && own !== null
    && own.kind === "desktop"
    && own.removedRevision === null
    && !own.anchor;
}

/** Whether this is a desktop beside the anchor, enrolled even if since removed, that does not hold it. */
function enrolledDesktopInContest(context: SyncAuthorityContext): boolean {
  const own = syncOwnDevice(context.authority);
  return !context.mobileLayout
    && reachesAnchorDirectly(context)
    && own !== null
    && own.kind === "desktop"
    && !own.anchor;
}

/** Whether this enrolled admin desktop may take the anchor in a planned handover. */
export function canTakeSyncAnchor(context: SyncAuthorityContext): boolean {
  return adminHere(context)
    && !context.authority.frozen
    && enrolledDesktopBesideAnchor(context);
}

/**
 * Whether this enrolled admin desktop may sign a forced handover to itself because the anchor
 * stopped answering. A pause for an earlier handover does not block it, since a lost anchor
 * may be what left the space paused.
 */
export function canForceSyncAnchor(context: SyncAuthorityContext): boolean {
  return adminHere(context)
    && context.anchorUnreachableSinceMs !== null
    && enrolledDesktopBesideAnchor(context);
}

/** The anchor's enrolled entry, when it is another live device this installation could quarantine. */
export function syncQuarantinableAnchor(authority: SyncAuthorityView): SyncAuthorityDevice | null {
  const anchor = authority.devices.find((entry) => entry.anchor) ?? null;
  if (!anchor || anchor.device.ownDevice || anchor.removedRevision !== null || anchor.quarantined) return null;
  return anchor;
}

/** Whether this device may keep or discard late changes. */
export function canResolveSyncLateChanges(context: SyncAuthorityContext): boolean {
  return adminHere(context);
}

/** Whether this admin desktop may add or remove the vault's server. */
export function canManageSyncServer(context: SyncAuthorityContext): boolean {
  return adminHere(context);
}

/** Whether this device may show, save, and replace the recovery kit. */
export function canManageSyncRecoveryKit(context: SyncAuthorityContext): boolean {
  return adminHere(context);
}

/**
 * Whether this admin desktop may replace the recovery kit. Only the anchor's own admin key
 * installs the new kit's recovery key, so only the anchor offers the replacement.
 */
export function canInstallSyncRecoveryKey(context: SyncAuthorityContext): boolean {
  const own = syncOwnDevice(context.authority);
  return adminHere(context) && own !== null && own.anchor && own.removedRevision === null;
}

/**
 * Whether this desktop may replace the printed recovery kit with its code. The old kit signs
 * the replacement, so any live enrolled desktop offers it, admin or not, while the space is not
 * frozen.
 */
export function canRotateSyncRecoveryKit(context: SyncAuthorityContext): boolean {
  const own = syncOwnDevice(context.authority);
  return !context.mobileLayout
    && !context.authority.frozen
    && own !== null
    && own.kind === "desktop"
    && own.removedRevision === null;
}

/**
 * How this desktop may use a recovery kit, or null when it may not. An enrolled desktop that is
 * not an admin yet proposes its promotion while its last exchange reached the anchor; an enrolled
 * one forces the handover to itself once the anchor stopped answering. A desktop that is not
 * enrolled cannot use a kit, since the forced anchor must already be an enrolled device. When a
 * contest offers the kit, any enrolled desktop that is not the anchor, admin or not,
 * forces the handover with it, even one a losing branch removed, since the kit may continue from
 * before that removal.
 */
export function syncRecoveryKitUse(
  context: SyncAuthorityContext,
  state: SyncState,
  kitContested = false,
): SyncKitUse | null {
  if (kitContested && enrolledDesktopInContest(context)) return "force";
  if (context.authority.ownIsAdmin) return null;
  if (context.anchorUnreachableSinceMs !== null) return enrolledDesktopBesideAnchor(context) ? "force" : null;
  const own = syncOwnDevice(context.authority);
  const proposing = !context.mobileLayout
    && !context.authority.frozen
    && own !== null
    && own.kind === "desktop"
    && own.removedRevision === null
    && ANCHOR_REACHABLE_STATES.includes(state);
  return proposing ? "propose" : null;
}

/** Whether this device may reset sync state: only the coordinating desktop can. */
export function canResetSyncState(statusRole: SyncRole | null, mobileLayout: boolean): boolean {
  return !mobileLayout && statusRole === "hub";
}

/**
 * Names an enrolled device for the authority list. This device shows the name the other devices see, marked as this
 * device, and falls back to a plain "This device" while it has no name.
 */
export function syncAuthorityDeviceName(t: Translate, device: SyncAuthorityDevice): string {
  if (device.device.ownDevice) {
    const given = syncDeviceGivenName(device.device);
    return given ? t("sync.authority.ownDeviceName", given) : t("sync.authority.thisDevice");
  }
  return syncDeviceName(device.device, t("sync.authority.thisDevice"), t("sync.authority.unnamedDevice"));
}

/**
 * Asks to confirm a device's removal. A device that syncs through a VPN keeps its place there, so the text also says to
 * remove it from the VPN.
 */
export function syncDeviceRemovalMessage(t: Translate, device: SyncAuthorityDevice, status: Pick<SyncStatusView, "connection">): string {
  const message = t("sync.authority.removeMessage", syncAuthorityDeviceName(t, device));
  return status.connection?.network === "overlay" ? `${message} ${t("sync.authority.removeFromVpn")}` : message;
}

/**
 * Splits a kit code into display lines of whole groups. The code arrives grouped by the native
 * side; the groups are kept as they are.
 */
export function syncKitCodeLines(code: string, groupsPerLine = SYNC_KIT_GROUPS_PER_LINE): string[] {
  if (!Number.isSafeInteger(groupsPerLine) || groupsPerLine < 1) throw new Error("groupsPerLine must be a positive integer");
  const groups = code.trim().split(KIT_GROUP_SEPARATOR).filter((group) => group.length > 0);
  const lines: string[] = [];
  for (let index = 0; index < groups.length; index += groupsPerLine) {
    lines.push(groups.slice(index, index + groupsPerLine).join(KIT_GROUP_SEPARATOR));
  }
  return lines;
}

/** Crockford base32 alphabet of kit codes, which the blurred placeholder draws from. */
const KIT_PLACEHOLDER_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/** Stride through the alphabet, coprime with its length, so neighboring placeholder characters differ. */
const KIT_PLACEHOLDER_STRIDE = 7;

/**
 * Code shown blurred in place of a kit code until the user reveals it. It has one line of groups fewer than the
 * code, so the reveal visibly changes its length, and characters that depend only on their position, so undoing
 * the blur leaks nothing.
 */
export function syncKitPlaceholderCode(code: string, groupsPerLine = SYNC_KIT_GROUPS_PER_LINE): string {
  const groups = code.trim().split(KIT_GROUP_SEPARATOR).filter((group) => group.length > 0);
  const lastFullLineStart = Math.floor((groups.length - 1) / groupsPerLine - 1) * groupsPerLine;
  const kept = lastFullLineStart >= 0
    ? [...groups.slice(0, lastFullLineStart), ...groups.slice(lastFullLineStart + groupsPerLine)]
    : groups;
  let position = 0;
  return kept
    .map((group) => group.replace(/./g, () => {
      const character = KIT_PLACEHOLDER_ALPHABET[(position * KIT_PLACEHOLDER_STRIDE + 3) % KIT_PLACEHOLDER_ALPHABET.length];
      position += 1;
      return character;
    }))
    .join(KIT_GROUP_SEPARATOR);
}

/** Default file name of a saved recovery kit. */
export function syncKitFileName(t: Translate): string {
  return `${t("sync.kit.fileName")}.txt`;
}

/**
 * Composes the plain text recovery kit file: title, save time, warning, and the grouped code.
 *
 * @param savedAtMs When the user saves the file, in Unix milliseconds.
 */
export function syncKitFileText(t: Translate, locale: AppLocale, code: string, savedAtMs: number): string {
  return [
    t("sync.kit.fileTitle"),
    "",
    t("sync.kit.fileCreated", formatDateTime(locale, savedAtMs, { dateStyle: "long", timeStyle: "short" })),
    "",
    t("sync.kit.fileWarning"),
    "",
    t("sync.kit.fileCode"),
    ...syncKitCodeLines(code),
    "",
  ].join("\n");
}

/** Labels what a proposal changes, naming its device when it names one. */
export function syncOutboxChangeLabel(t: Translate, entry: SyncOutboxEntry): string {
  const device = entry.target
    ? syncDeviceName(entry.target, t("sync.authority.thisDevice"), t("sync.authority.unnamedDevice"))
    : t("sync.authority.unnamedDevice");
  switch (entry.change) {
    case "enroll": return t("sync.outbox.change.enroll", device);
    case "remove": return t("sync.outbox.change.remove", device);
    case "makeAdmin": return t("sync.outbox.change.makeAdmin", device);
    case "makeMember": return t("sync.outbox.change.makeMember", device);
    case "replaceRecoveryKit": return t("sync.outbox.change.replaceRecoveryKit");
    case "resolveLate": return t("sync.outbox.change.resolveLate");
    case "handover": return t("sync.outbox.change.handover");
    case "serverConfig": return t("sync.outbox.change.serverConfig");
    case "unknown": return t("sync.outbox.change.unknown");
  }
}

function outboxStateLabel(t: Translate, state: SyncOutboxState): string {
  switch (state) {
    case "pending": return t("sync.outbox.state.pending");
    case "awaitingUpdate": return t("sync.outbox.state.awaitingUpdate");
    case "held": return t("sync.outbox.state.held");
    case "rejected": return t("sync.outbox.state.rejected");
    case "lapsed": return t("sync.outbox.state.lapsed");
  }
}

/** Explains why the anchor refused a proposal. */
export function syncRejectionLabel(t: Translate, rejection: SyncProposalRejection): string {
  switch (rejection) {
    case "not_anchor": return t("sync.outbox.rejection.not_anchor");
    case "wrong_space": return t("sync.outbox.rejection.wrong_space");
    case "not_admin": return t("sync.outbox.rejection.not_admin");
    case "malformed": return t("sync.outbox.rejection.malformed");
    case "unsupported_entry": return t("sync.outbox.rejection.unsupported_entry");
    case "already_enrolled": return t("sync.outbox.rejection.already_enrolled");
    case "unknown_device": return t("sync.outbox.rejection.unknown_device");
    case "device_removed": return t("sync.outbox.rejection.device_removed");
    case "names_anchor": return t("sync.outbox.rejection.names_anchor");
    case "admin_not_desktop": return t("sync.outbox.rejection.admin_not_desktop");
    case "last_admin": return t("sync.outbox.rejection.last_admin");
    case "unknown_removal": return t("sync.outbox.rejection.unknown_removal");
    case "handover_conflict": return t("sync.outbox.rejection.handover_conflict");
    case "epoch_frozen": return t("sync.outbox.rejection.epoch_frozen");
    case "catching_up": return t("sync.outbox.rejection.catching_up");
    case "device_quarantined": return t("sync.outbox.rejection.device_quarantined");
    case "key_unavailable": return t("sync.outbox.rejection.key_unavailable");
    case "anchor_only": return t("sync.outbox.rejection.anchor_only");
    case "rotation_pending": return t("sync.outbox.rejection.rotation_pending");
    case "scope_taken": return t("sync.outbox.rejection.scope_taken");
    case "unknown_person": return t("sync.outbox.rejection.unknown_person");
    case "person_admitted": return t("sync.outbox.rejection.person_admitted");
    case "not_permitted": return t("sync.outbox.rejection.not_permitted");
    case "above_own_access": return t("sync.outbox.rejection.above_own_access");
    case "names_owner": return t("sync.outbox.rejection.names_owner");
    case "space_closed": return t("sync.outbox.rejection.space_closed");
    case "people_remain": return t("sync.outbox.rejection.people_remain");
    case "not_parent_member": return t("sync.outbox.rejection.not_parent_member");
    case "not_own_device": return t("sync.outbox.rejection.not_own_device");
    case "author_not_device": return t("sync.outbox.rejection.author_not_device");
    case "child_not_bound": return t("sync.outbox.rejection.child_not_bound");
    case "not_listed": return t("sync.outbox.rejection.not_listed");
    case "newer_entry": return t("sync.outbox.rejection.newer_entry");
  }
}

/** Describes where a proposal stands, with the anchor's reason when it was refused. */
export function syncOutboxStateLine(t: Translate, entry: SyncOutboxEntry): string {
  const state = outboxStateLabel(t, entry.state);
  return entry.rejection ? `${state}. ${syncRejectionLabel(t, entry.rejection)}` : state;
}

function lateKindLabel(t: Translate, kind: SyncLateKind): string {
  switch (kind) {
    case "values": return t("sync.late.kind.values");
    case "tombstone": return t("sync.late.kind.tombstone");
    case "created": return t("sync.late.kind.created");
  }
}

/** Says what the removed device did to the row, on which device, and when when known. */
export function syncLateChangeOrigin(
  t: Translate,
  locale: AppLocale,
  change: SyncLateChange,
  nowMs: number,
): string {
  const kind = lateKindLabel(t, change.kind);
  const device = syncDeviceName(change.device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"));
  if (change.changedAtMs === null) return t("sync.late.by", kind, device);
  return t("sync.late.byAt", kind, device, formatSyncTime(t, locale, change.changedAtMs, nowMs));
}

/** Stable key of a late change in lists and busy state. */
export function syncLateChangeKey(change: SyncLateChange): string {
  return `${change.removalRevision}:${change.table}:${change.rowKey}`;
}

/**
 * Says since when no pass reached the anchor, or returns null while it answers. The status
 * tracks this on enrolled devices and on a coordinator whose anchor is a server.
 */
export function syncAnchorUnreachableLine(
  t: Translate,
  locale: AppLocale,
  status: SyncStatusView,
  nowMs: number,
): string | null {
  if (status.anchorUnreachableSinceMs === null) return null;
  return t("sync.authority.anchorUnreachable", formatSyncTime(t, locale, status.anchorUnreachableSinceMs, nowMs));
}

/**
 * Whether this device may be told to take over the anchor after a long wait: an enrolled admin
 * desktop beside the anchor, the only kind of device that can act on it.
 */
export function canSuggestSyncHandover(context: SyncAuthorityContext | null): boolean {
  return context !== null && adminHere(context) && enrolledDesktopBesideAnchor(context);
}

/** What the interface says about changes the anchor has not confirmed storing. */
export interface SyncUnconfirmedNotice {
  lines: string[];
  /** Whether the oldest change waited long enough to suggest taking the anchor. */
  suggestHandover: boolean;
}

/**
 * Describes unconfirmed changes and the superseded versions kept for them, or returns null when
 * there are neither. The handover suggestion measures the age of the oldest unconfirmed change.
 *
 * @param canSuggest Whether this device may take over the anchor, from `canSuggestSyncHandover`.
 * @param thresholdMs Age of the oldest unconfirmed change after which a handover is suggested.
 */
export function syncUnconfirmedNotice(
  t: Translate,
  locale: AppLocale,
  status: SyncStatusView,
  nowMs: number,
  canSuggest: boolean,
  thresholdMs = SYNC_HANDOVER_SUGGESTION_MS,
): SyncUnconfirmedNotice | null {
  if (status.unconfirmed === 0 && status.displacedVersions === 0) return null;
  const lines: string[] = [];
  const oldest = status.oldestUnconfirmedAtMs;
  if (status.unconfirmed > 0) {
    lines.push(t("sync.unconfirmed", status.unconfirmed));
    if (oldest !== null) lines.push(t("sync.unconfirmedSince", formatSyncTime(t, locale, oldest, nowMs)));
  }
  if (status.displacedVersions > 0) lines.push(t("sync.displaced", status.displacedVersions));
  const suggestHandover = canSuggest && status.unconfirmed > 0 && oldest !== null && nowMs - oldest >= thresholdMs;
  if (suggestHandover) lines.push(t("sync.unconfirmedHandover", Math.floor(thresholdMs / DAY_MS)));
  return { lines, suggestHandover };
}

const DEVICE_KIND_ORDER: Readonly<Record<SyncAuthorityDevice["kind"], number>> = { desktop: 0, mobile: 1, server: 2 };

/**
 * Orders enrolled devices the way every device list shows them: computers, then phones, then servers, with this device
 * first among its kind and the rest by name.
 *
 * @param devices The enrolled devices.
 * @param name Names a device as the list shows it.
 * @param locale Locale whose collation orders the names.
 */
export function syncSortedDevices(
  devices: readonly SyncAuthorityDevice[],
  name: (device: SyncAuthorityDevice) => string,
  locale: AppLocale,
): SyncAuthorityDevice[] {
  const collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
  return [...devices].sort((left, right) =>
    DEVICE_KIND_ORDER[left.kind] - DEVICE_KIND_ORDER[right.kind]
    || Number(right.device.ownDevice) - Number(left.device.ownDevice)
    || collator.compare(name(left), name(right))
    || left.device.deviceId.localeCompare(right.device.deviceId));
}
