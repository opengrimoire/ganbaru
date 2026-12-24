import { Temporal } from "@js-temporal/polyfill";
import type {
  SyncDegradedReason,
  SyncDeviceRef,
  SyncErrorCode,
  SyncRelayProblem,
  SyncRole,
  SyncState,
  SyncStatusView,
} from "$lib/api/sync";
import type { AppLocale } from "$lib/i18n/locales";
import { formatDateTime, formatNumber, formatRelativeMinutes } from "$lib/i18n/formatters";
import type { Translate, TranslationKey } from "$lib/i18n/translator.svelte";
import { type DeviceNames, deviceNames } from "./device-names.svelte";
import type { SyncPresentationRegistry } from "./presentation-registry";
import type { ServerRole } from "./server-update";

const MINUTE_MS = 60_000;
const RELATIVE_LIMIT_MINUTES = 60;

/** States in which a manual sync request has nothing to do. */
const IDLE_REQUEST_STATES: readonly SyncState[] = ["off", "paused", "syncing"];

/**
 * Formats an edit or exchange time: relative within the last hour, absolute after.
 *
 * @param t Translator for relative labels.
 * @param locale Locale for absolute dates.
 * @param atMs Time of the event in Unix milliseconds.
 * @param nowMs Current time in Unix milliseconds.
 */
export function formatSyncTime(t: Translate, locale: AppLocale, atMs: number, nowMs: number): string {
  const minutesAgo = Math.max(0, (nowMs - atMs) / MINUTE_MS);
  if (minutesAgo < RELATIVE_LIMIT_MINUTES) return formatRelativeMinutes(t, -minutesAgo);
  return formatDateTime(locale, atMs, { dateStyle: "medium", timeStyle: "short" });
}

/**
 * Labels the last completed exchange, or that none happened yet. A hub waits for its devices instead of starting
 * exchanges, so without a time it says what it does for them.
 */
export function syncLastExchangeLabel(
  t: Translate,
  locale: AppLocale,
  status: SyncStatusView,
  nowMs: number,
): string {
  if (status.lastExchangeAtMs === null) {
    return status.role === "hub" ? syncRoleLabel(t, status.role) : t("sync.neverExchanged");
  }
  return t("sync.lastExchange", formatSyncTime(t, locale, status.lastExchangeAtMs, nowMs));
}

/** Counts the local changes that did not sync yet, or `null` when there are none. */
function syncPendingLine(t: Translate, status: SyncStatusView): string | null {
  return status.pendingLocalChanges > 0 ? t("sync.pending", status.pendingLocalChanges) : null;
}

/**
 * Describes the service state under its headline: the waiting local changes, or the last exchange when there are none
 * or the headline already counts them.
 */
export function syncStatusDescription(
  t: Translate,
  locale: AppLocale,
  status: SyncStatusView,
  nowMs: number,
): string {
  const pending = syncPendingLine(t, status);
  return pending === null || pending === syncHeadline(t, status) ? syncLastExchangeLabel(t, locale, status, nowMs) : pending;
}

/**
 * Describes held operations, one line per nonzero reason.
 */
export function syncHeldLines(t: Translate, status: SyncStatusView): string[] {
  const lines: string[] = [];
  if (status.held.newerFormat > 0) lines.push(t("sync.heldNewerFormat", status.held.newerFormat));
  if (status.held.newerManifest > 0) lines.push(t("sync.heldNewerManifest", status.held.newerManifest));
  if (status.held.invalid > 0) lines.push(t("sync.heldInvalid", status.held.invalid));
  return lines;
}

/** A conflict line of one replicated table. */
export interface SyncConflictLine {
  table: string;
  line: string;
}

/**
 * Describes open conflicts, one line per table with conflicted rows, in the words of the domain
 * that owns the table.
 */
export function syncConflictLines(
  t: Translate,
  presentations: SyncPresentationRegistry,
  status: SyncStatusView,
): SyncConflictLine[] {
  return status.conflicts
    .filter((entry) => entry.count > 0)
    .map((entry) => ({ table: entry.table, line: presentations.conflictLine(t, entry.table, entry.count) }));
}

/** Counts recovery offers across all synced tables. */
export function syncRecoveryTotal(status: SyncStatusView): number {
  return status.recovery.reduce((total, entry) => total + entry.count, 0);
}

/** Whether a manual sync request can start an exchange. */
export function canRequestSync(status: SyncStatusView): boolean {
  return !IDLE_REQUEST_STATES.includes(status.state);
}

/**
 * Names the device behind a version or edit.
 *
 * @param device The device reference from the native side.
 * @param ownLabel Label for this device.
 * @param unknownLabel Label for a device whose name is unknown here.
 * @param names Names the user gave their devices, which win over enrolled labels.
 */
export function syncDeviceName(
  device: SyncDeviceRef,
  ownLabel: string,
  unknownLabel: string,
  names: DeviceNames = deviceNames(),
): string {
  if (device.ownDevice) return ownLabel;
  return names[device.deviceId] ?? device.deviceLabel ?? unknownLabel;
}

/**
 * The name a device shows to the other devices: the name the user gave it, else its enrolled label.
 *
 * @param device The device reference from the native side.
 * @param names Names the user gave their devices.
 */
export function syncDeviceGivenName(device: SyncDeviceRef, names: DeviceNames = deviceNames()): string | null {
  return names[device.deviceId] ?? device.deviceLabel;
}

/**
 * The app version a device last reported: this device's own build, else the build the device reported to this one.
 *
 * @param status The sync status with the builds this device saw.
 * @param device The device reference from the native side.
 */
export function syncDeviceVersion(status: SyncStatusView, device: SyncDeviceRef): string | null {
  if (device.ownDevice) return status.builds.thisDevice?.appVersion ?? null;
  return status.builds.devices.find((build) => build.device.deviceId === device.deviceId)?.appVersion ?? null;
}

/**
 * When another device stopped answering this one, as its last contact in milliseconds, or null while it answers or
 * nothing was heard from it since the app started. This device never counts.
 *
 * @param status The sync status with the builds and reachability this device saw.
 * @param device The device reference from the native side.
 */
export function syncDeviceUnreachableSince(status: SyncStatusView, device: SyncDeviceRef): number | null {
  if (device.ownDevice) return null;
  const build = status.builds.devices.find((entry) => entry.device.deviceId === device.deviceId);
  return build?.reachable === false ? build.observedAtMs : null;
}

/**
 * Whether sync cannot reach any other device: this device is offline, or every other device it heard from since the
 * app started stopped answering.
 */
export function syncCannotReachDevices(status: SyncStatusView): boolean {
  if (status.state === "offline") return true;
  if (status.state === "off" || status.paused) return false;
  const known = status.builds.devices.filter((build) => !build.device.ownDevice && build.reachable !== null);
  return known.length > 0 && known.every((build) => build.reachable === false);
}

/** Formats a time as `YYYY-MM-DD HH:MM` in this device's time zone. */
export function syncShortTimestamp(ms: number, timeZone: string = Temporal.Now.timeZoneId()): string {
  const time = Temporal.Instant.fromEpochMilliseconds(ms).toZonedDateTimeISO(timeZone).toPlainDateTime();
  return `${time.toPlainDate().toString()} ${time.toPlainTime().toString({ smallestUnit: "minute" })}`;
}

/**
 * Describes devices whose edits carry clocks far ahead of this device, without repeated lines.
 * Those edits win concurrent changes until the clocks agree.
 */
export function syncClockAheadLines(t: Translate, status: SyncStatusView): string[] {
  const lines = status.clockAheadDevices.map((device) =>
    device.ownDevice
      ? t("sync.clockAheadOwn")
      : t("sync.clockAhead", syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"))),
  );
  return [...new Set(lines)];
}

/**
 * Describes each enrolled device the coordinator does not count toward stability, keyed by
 * device id: a dormant device that will need a fresh copy of the vault, or one that must be
 * added again.
 */
export function syncUncountedDeviceLines(t: Translate, status: SyncStatusView): { deviceId: string; line: string }[] {
  return status.uncountedDevices.map(({ device, standing }) => {
    const name = syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"));
    const line = standing === "dormant" ? t("sync.uncounted.dormant", name) : t("sync.uncounted.addAgainRequired", name);
    return { deviceId: device.deviceId, line };
  });
}

/**
 * Describes when each enrolled device last acknowledged, keyed by device id, with the time the
 * coordinator stored that acknowledgement. Empty away from the coordinator.
 */
export function syncDeviceAcknowledgementLines(
  t: Translate,
  locale: AppLocale,
  status: SyncStatusView,
  nowMs: number,
): { deviceId: string; line: string }[] {
  return status.deviceAcknowledgements.map(({ device, lastAcknowledgedAtMs }) => {
    const name = syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"));
    const line = lastAcknowledgedAtMs === null
      ? t("sync.acknowledgement.none", name)
      : t("sync.acknowledgement.last", name, formatSyncTime(t, locale, lastAcknowledgedAtMs, nowMs));
    return { deviceId: device.deviceId, line };
  });
}

/** The status error codes a version gap reports, which the version lines already explain. */
const VERSION_ERROR_CODES: readonly SyncErrorCode[] = ["serverNeedsUpdate", "deviceNeedsUpdate"];

/** Whether `code` reports a version gap that {@link syncVersionLines} explains. */
export function isSyncVersionErrorCode(code: SyncErrorCode | null): boolean {
  return code !== null && VERSION_ERROR_CODES.includes(code);
}

/** Whether any side of sync needs an update, which the sync button marks with a warning. */
export function syncHasVersionProblem(status: SyncStatusView): boolean {
  const versions = status.versions;
  return (
    versions.thisDevice.length > 0 ||
    versions.olderDevices.length > 0 ||
    versions.serverNeedsUpdate ||
    versions.relayNeedsUpdate
  );
}

/**
 * Names who needs an update in one short headline, this device first, or `null` without a version problem.
 */
export function syncVersionHeadline(t: Translate, status: SyncStatusView): string | null {
  const versions = status.versions;
  if (versions.thisDevice.length > 0) return t("sync.versions.thisDevice");
  const [device, ...others] = versions.olderDevices;
  if (device !== undefined) {
    return others.length > 0
      ? t("sync.versions.devices")
      : t("sync.versions.device", syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice")));
  }
  if (versions.serverNeedsUpdate) return t("sync.versions.server");
  if (versions.relayNeedsUpdate) return t("sync.versions.relay");
  return null;
}

/** One version problem in a sentence, naming the self-hosted server it asks to update, if any. */
export interface SyncVersionLine {
  text: string;
  /** The server that needs an update, whose steps can be shown, or null when a device does. */
  server: ServerRole | null;
}

/**
 * Explains each version problem in one sentence. Held operations are left to {@link syncHeldLines}, which counts them.
 */
export function syncVersionLines(t: Translate, status: SyncStatusView): SyncVersionLine[] {
  const versions = status.versions;
  const deviceLine = (text: string): SyncVersionLine => ({ text, server: null });
  const lines = versions.thisDevice
    .filter((source) => source !== "heldOperations")
    .map((source) => deviceLine(t(`sync.versions.newer.${source}`)));
  for (const device of versions.olderDevices) {
    lines.push(
      deviceLine(
        t("sync.versions.olderDevice", syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"))),
      ),
    );
  }
  if (versions.serverNeedsUpdate) lines.push({ text: t("sync.versions.olderServer"), server: "anchor" });
  if (versions.relayNeedsUpdate) lines.push({ text: t("sync.versions.olderRelay"), server: "relay" });
  return lines;
}

/** One sync warning as the sync control lists it: who or what is affected, then what happened, with counts. */
export interface SyncWarning {
  key: string;
  title: string;
  detail: string;
}

/**
 * Lists the sync warnings the sync control shows: version problems, this device first, then held changes, which
 * carry their counts.
 */
export function syncWarnings(t: Translate, status: SyncStatusView): SyncWarning[] {
  const versions = status.versions;
  const thisDevice = t("sync.warnings.updateNeeded");
  const warnings: SyncWarning[] = versions.thisDevice
    .filter((source) => source !== "heldOperations")
    .map((source) => ({ key: `newer-${source}`, title: thisDevice, detail: t(`sync.warnings.newer.${source}`) }));
  if (status.held.newerFormat > 0) {
    warnings.push({ key: "held-format", title: thisDevice, detail: t("sync.heldNewerFormat", status.held.newerFormat) });
  }
  if (status.held.newerManifest > 0) {
    warnings.push({
      key: "held-manifest",
      title: thisDevice,
      detail: t("sync.warnings.heldNewerManifest", status.held.newerManifest),
    });
  }
  for (const device of versions.olderDevices) {
    const name = syncDeviceName(device, t("sync.recovery.thisDevice"), t("sync.recovery.otherDevice"));
    warnings.push({ key: `older-${device.deviceId}`, title: t("sync.warnings.deviceUpdateNeeded", name), detail: t("sync.warnings.older") });
  }
  if (versions.serverNeedsUpdate) {
    warnings.push({ key: "older-server", title: t("sync.warnings.serverUpdateNeeded"), detail: t("sync.warnings.older") });
  }
  if (versions.relayNeedsUpdate) {
    warnings.push({ key: "older-relay", title: t("sync.warnings.relayUpdateNeeded"), detail: t("sync.warnings.older") });
  }
  if (status.held.invalid > 0) {
    warnings.push({ key: "held-invalid", title: t("sync.warnings.invalid"), detail: t("sync.heldInvalid", status.held.invalid) });
  }
  return warnings;
}

/**
 * Labels the service state, naming who needs an update instead of a bare offline or error when a version gap is
 * the cause, and counting the waiting local changes instead of calling the device up to date.
 */
export function syncHeadline(t: Translate, status: SyncStatusView): string {
  if (status.state === "offline" || status.state === "error") {
    const headline = syncVersionHeadline(t, status);
    if (headline !== null) return headline;
  }
  if (status.state === "idle") return syncPendingLine(t, status) ?? syncStateLabel(t, status.state);
  return syncStateLabel(t, status.state);
}

/** Labels the service state. */
export function syncStateLabel(t: Translate, state: SyncState): string {
  switch (state) {
    case "off": return t("sync.state.off");
    case "idle": return t("sync.state.idle");
    case "syncing": return t("sync.state.syncing");
    case "offline": return t("sync.state.offline");
    case "paused": return t("sync.state.paused");
    case "waiting_for_identity": return t("sync.state.waiting_for_identity");
    case "error": return t("sync.state.error");
  }
}

/** States in which the last reached connection still describes the current link. */
const CONNECTED_STATES: readonly SyncState[] = ["idle", "syncing"];

/**
 * Labels how this device reaches its coordinator, or `null` when it is the coordinator or the
 * last reached connection no longer describes the current link.
 */
export function syncConnectionLabel(t: Translate, status: SyncStatusView): string | null {
  if (status.role !== "client" || status.connection === null || !CONNECTED_STATES.includes(status.state)) return null;
  const { network, address } = status.connection;
  return network === "lan" ? t("sync.connection.lan", address) : t("sync.connection.overlay", address);
}

/** A recovery action a degraded reason offers. */
export type SyncDegradedAction = "openBatterySettings";

/** Labels the button that runs a degraded reason's recovery action. */
export function syncDegradedActionLabel(t: Translate, action: SyncDegradedAction): string {
  switch (action) {
    case "openBatterySettings":
      return t("sync.degraded.openBatterySettings");
  }
}

/** One degraded reason with its explanation and recovery action. */
export interface SyncDegradedRow {
  reason: SyncDegradedReason;
  label: string;
  action: SyncDegradedAction | null;
}

/**
 * Explains each degraded reason with its recovery action. A firewall that blocks this desktop's own listener, on
 * the coordinator or on a member, has no row: the Local network access setting above the section already shows and
 * changes it.
 */
export function syncDegradedRows(t: Translate, status: SyncStatusView): SyncDegradedRow[] {
  return status.degraded.flatMap((reason): SyncDegradedRow[] => {
    switch (reason) {
      case "backgroundRestricted":
        return [{ reason, label: t("sync.degraded.backgroundRestricted"), action: "openBatterySettings" }];
      case "standbyRestricted":
        return [{ reason, label: t("sync.degraded.standbyRestricted"), action: "openBatterySettings" }];
      case "localNetworkDenied":
        return [{ reason, label: t("sync.degraded.localNetworkDenied"), action: null }];
      case "firewallAuthorizationRequired":
        return status.role === "hub" ? [] : [{ reason, label: t("sync.degraded.firewallClient"), action: null }];
      case "firewallPeerListenerBlocked":
        return [];
    }
  });
}

/** The unit relay storage is shown in, with one fraction digit. */
const STORAGE_UNIT: Intl.NumberFormatOptions = { style: "unit", unit: "megabyte", maximumFractionDigits: 1 };
const BYTES_PER_MEGABYTE = 1_000_000;

/**
 * Describes what the last relay pass moved and what still waits, one line per nonzero count,
 * with the relay's storage use when it reports a quota. Empty without a relay pass.
 */
export function syncRelayLines(t: Translate, locale: AppLocale, status: SyncStatusView, nowMs: number): string[] {
  const relay = status.relay;
  if (relay === null) return [];
  const lines = [t("sync.relay.lastPass", formatSyncTime(t, locale, relay.lastPassAtMs, nowMs))];
  if (relay.sent > 0) lines.push(t("sync.relay.sent", relay.sent));
  if (relay.received > 0) lines.push(t("sync.relay.received", relay.received));
  if (relay.uploadedFiles > 0) lines.push(t("sync.relay.uploadedFiles", relay.uploadedFiles));
  if (relay.downloadedFiles > 0) lines.push(t("sync.relay.downloadedFiles", relay.downloadedFiles));
  if (relay.deferredFiles > 0) lines.push(t("sync.relay.deferredFiles", relay.deferredFiles));
  if (relay.quotaBytes > 0) {
    const megabytes = (bytes: number) => formatNumber(locale, bytes / BYTES_PER_MEGABYTE, STORAGE_UNIT);
    lines.push(t("sync.relay.storage", megabytes(relay.storedBytes), megabytes(relay.quotaBytes)));
  }
  if (relay.problem !== null) {
    lines.push(t("sync.relay.problem", syncRelayProblemLabel(t, relay.problem)));
    lines.push(
      relay.lastContactAtMs === null
        ? t("sync.relay.noContact")
        : t("sync.relay.lastContact", formatSyncTime(t, locale, relay.lastContactAtMs, nowMs)),
    );
  }
  return lines;
}

/** Catalog message that explains each error code a sync status can report. */
export const SYNC_ERROR_MESSAGE_KEYS = {
  writerLimit: "sync.writerLimit",
  bootstrapRequired: "sync.bootstrapRequired",
  coordinatorRemoved: "sync.coordinatorRemoved",
  serverNeedsUpdate: "sync.server.errors.serverNeedsUpdate",
  deviceNeedsUpdate: "sync.deviceNeedsUpdate",
  forkClaimUnproven: "sync.forkClaimUnproven",
} as const satisfies Record<SyncErrorCode, TranslationKey>;

/**
 * Explains why sync stopped, from the status error code. The native error text is never shown;
 * a failure without a code gets a generic localized message.
 *
 * @param t Translator.
 * @param code The status `lastErrorCode`.
 */
export function syncErrorMessage(t: Translate, code: SyncErrorCode | null): string {
  return code === null ? t("sync.errorDetail") : t(SYNC_ERROR_MESSAGE_KEYS[code]);
}

/** Explains a typed relay problem in the user's language. */
export function syncRelayProblemLabel(t: Translate, problem: SyncRelayProblem): string {
  return t(`sync.server.problems.${problem}`);
}

/**
 * Describes where this device's own changes stand on the way through the relay: saved here and
 * not on the relay yet, received by the relay and waiting for the anchor, or all confirmed. The
 * relay count is the unconfirmed changes the relay already holds, so it is an upper bound when
 * the anchor has not reported on changes that moved directly. A pass that ended before the
 * relay reported what it holds proves nothing reached it, so every unconfirmed change counts as
 * saved here. Empty without a relay pass.
 */
export function syncDeliveryLines(t: Translate, status: SyncStatusView): string[] {
  const relay = status.relay;
  if (relay === null) return [];
  const lines: string[] = [];
  const undelivered = relay.undelivered ?? status.unconfirmed;
  if (undelivered > 0) lines.push(t("sync.delivery.saved", undelivered));
  const atRelay = Math.max(0, status.unconfirmed - undelivered);
  if (atRelay > 0) lines.push(t("sync.delivery.receivedByRelay", atRelay));
  if (lines.length === 0 && status.unconfirmed === 0 && status.pendingLocalChanges === 0) {
    lines.push(t("sync.delivery.confirmed"));
  }
  return lines;
}

/** Describes this device's place in the sync topology. */
export function syncRoleLabel(t: Translate, role: SyncRole): string {
  return role === "hub" ? t("sync.role.hub") : t("sync.role.client");
}
