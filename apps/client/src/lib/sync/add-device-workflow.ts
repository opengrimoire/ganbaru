import type { PairingStatus } from "$lib/api/sync-devices";
import type { Translate } from "$lib/i18n/translator.svelte";
import { localizedErrorText } from "$lib/i18n/user-errors";

interface EnrolledDeviceIdentity {
  deviceId: string;
}

function errorText(cause: unknown): string {
  if (cause instanceof Error) return cause.message;
  return typeof cause === "string" ? cause : String(cause);
}

function isConnectivityFailure(message: string): boolean {
  return message.includes("connect")
    || message.includes("unavailable")
    || message.includes("unreachable")
    || message.includes("timed out")
    || message.includes("transfer was interrupted")
    || message.includes("network");
}

/** Whether startup disabled device pairing because saved pairing state could not be loaded. */
export function isPairingDisabled(cause: unknown): boolean {
  return errorText(cause).toLowerCase().includes("device pairing is disabled");
}

/** Whether the coordinator refused the connection because its connection budget is full. */
function isCoordinatorBusy(message: string): boolean {
  return message.includes("handling too many connections");
}

/** Guidance when this device's sync network key is missing from or unreadable in the system keyring. */
function deviceKeyMessage(
  message: string,
): "syncDevices.deviceKeyMissing" | "syncDevices.deviceKeyUnavailable" | null {
  if (message.includes("sync network key is missing")) return "syncDevices.deviceKeyMissing";
  if (message.includes("sync network key could not be read")) {
    return "syncDevices.deviceKeyUnavailable";
  }
  return null;
}

/** Guidance for an enrollment the coordinator user declined, missed, or could not answer. */
function enrollmentApprovalMessage(
  message: string,
):
  | "syncDevices.enrollmentDeclined"
  | "syncDevices.enrollmentUnanswered"
  | "syncDevices.enrollmentBusy"
  | "syncDevices.enrollmentReplaced"
  | "syncDevices.enrollmentGone"
  | null {
  if (message.includes("the coordinator declined this device")) {
    return "syncDevices.enrollmentDeclined";
  }
  if (
    message.includes("did not approve this device in time")
    || message.includes("did not answer the enrollment")
  ) {
    return "syncDevices.enrollmentUnanswered";
  }
  if (message.includes("waiting for approval on the coordinator")) {
    return "syncDevices.enrollmentBusy";
  }
  if (message.includes("pairing code on the coordinator was replaced")) {
    return "syncDevices.enrollmentReplaced";
  }
  if (message.includes("no longer waiting for approval")) {
    return "syncDevices.enrollmentGone";
  }
  return null;
}

/** Guidance when copying the synced vault to this device is refused or cannot keep the replaced vault. */
function bootstrapRefusalMessage(
  message: string,
):
  | "syncDevices.replacedVaultBackupFailed"
  | "syncDevices.joinFolderNotEmpty"
  | "syncDevices.joinFolderInsideVault"
  | null {
  if (message.includes("vault this snapshot replaces could not be backed up")) {
    return "syncDevices.replacedVaultBackupFailed";
  }
  if (message.includes("folder chosen for the synced vault is not empty")) {
    return "syncDevices.joinFolderNotEmpty";
  }
  if (message.includes("folder chosen for the synced vault is inside another vault")) {
    return "syncDevices.joinFolderInsideVault";
  }
  return null;
}

/** Converts native device sync failures into concise localized recovery guidance. */
export function formatSyncDeviceError(cause: unknown, t: Translate): string {
  const localized = localizedErrorText(cause);
  if (localized) return localized;
  const lower = errorText(cause).toLowerCase();
  if (lower.includes("android background service did not pause")) {
    return t("syncDevices.androidServiceSlow");
  }
  if (isPairingDisabled(lower)) {
    return t("syncDevices.pairingDisabled");
  }
  const keyMessage = deviceKeyMessage(lower);
  if (keyMessage) return t(keyMessage);
  const enrollmentMessage = enrollmentApprovalMessage(lower);
  if (enrollmentMessage) return t(enrollmentMessage);
  const bootstrapMessage = bootstrapRefusalMessage(lower);
  if (bootstrapMessage) return t(bootstrapMessage);
  if (lower.includes("chat terminals")) {
    return t("syncDevices.blockerTerminal");
  }
  if (lower.includes("chat") && (lower.includes("active") || lower.includes("running"))) {
    return t("syncDevices.blockerChat");
  }
  if (lower.includes("pomodoro") || lower.includes("focus session")) {
    return t("syncDevices.blockerFocus");
  }
  if (lower.includes("transfer") && (lower.includes("finish") || lower.includes("active"))) {
    return t("syncDevices.blockerTransfer");
  }
  if (lower.includes("device_needs_update")) return t("syncDevices.thisDeviceNeedsUpdate");
  if (lower.includes("server_needs_update")) return t("syncDevices.otherDeviceNeedsUpdate");
  if (
    lower.includes("sync compatibility mismatch") ||
    lower.includes("sync network protocol version")
  ) {
    return t("syncDevices.incompatibleVersions");
  }
  if (lower.includes("already enrolled with another coordinator")) {
    return t("syncDevices.differentCoordinator");
  }
  if (lower.includes("synced vault is not active on this device")) {
    return t("syncDevices.syncedVaultInactive");
  }
  if (lower.includes("requested the vault too often")) {
    return t("syncDevices.bundleRequestLimit");
  }
  if (isCoordinatorBusy(lower)) {
    return t("syncDevices.coordinatorBusy");
  }
  if (lower.includes("vault is not active on the coordinator")) {
    return t("syncDevices.coordinatorVaultInactive");
  }
  if (isConnectivityFailure(lower)) {
    return t("syncDevices.unreachable");
  }
  return t("syncDevices.failed");
}

/** Explain invalid or expired pairing codes without exposing parser errors. */
export function formatPairingCodeError(cause: unknown, t: Translate): string {
  const lower = errorText(cause).toLowerCase();
  if (lower.includes("pairing invitation has expired")) {
    return t("syncDevices.codeExpired");
  }
  if (lower.includes("pairing invitation")) {
    return t("syncDevices.codeInvalid");
  }
  return formatSyncDeviceError(cause, t);
}

/** Reports whether an invitation enrolled a device absent when it was created. */
export function hasNewEnrolledDevice(
  deviceIdsAtInvitation: ReadonlySet<string>,
  devices: readonly EnrolledDeviceIdentity[],
): boolean {
  return devices.some((device) => !deviceIdsAtInvitation.has(device.deviceId));
}

/** What a computer knew when it showed its pairing code, so whatever happened since belongs to that code. */
export interface InvitationBaseline {
  deviceIds: ReadonlySet<string>;
  completedTransferId: string | null;
}

/** Records the devices and the latest completed copy that precede a pairing code. */
export function invitationBaseline(status: PairingStatus | null): InvitationBaseline {
  return {
    deviceIds: new Set(status?.devices.map((device) => device.deviceId)),
    completedTransferId: status?.lastCompletedCopy?.transferId ?? null,
  };
}

/**
 * Where adding a device stands in onboarding once the other device answered. `waiting` is the inviting computer
 * while the new device has no copy of the vault yet, and `added` names that device once it opened its copy.
 */
export type DeviceJoinStage =
  | { kind: "connecting" }
  | { kind: "copying" }
  | { kind: "failed"; error: string }
  | { kind: "waiting" }
  | { kind: "added"; deviceId: string | null };

/**
 * The stage onboarding shows for a join, or null while no device answered.
 *
 * An enrollment alone never counts as added on the inviting computer, because the new device can still fail to get
 * its copy of the vault.
 */
export function deviceJoinStage({ status, invited, approved, copiesOnEnroll, copyError }: {
  status: PairingStatus;
  /** The baseline of the code this screen showed, or null when it showed none. */
  invited: InvitationBaseline | null;
  /** Whether the user approved a device from this screen. */
  approved: boolean;
  /** Whether this device copies the synced vault as part of joining. */
  copiesOnEnroll: boolean;
  /** The error of the finished copy attempt, if it failed. */
  copyError: string | null;
}): DeviceJoinStage | null {
  if (status.coordinatorEndpoint !== null) {
    if (!copiesOnEnroll || status.replicaReady) return { kind: "added", deviceId: null };
    return copyError === null ? { kind: "copying" } : { kind: "failed", error: copyError };
  }
  const copy = status.lastCompletedCopy;
  if (
    copy
    && copy.transferId !== invited?.completedTransferId
    && status.devices.some((device) => device.deviceId === copy.deviceId)
  ) {
    return { kind: "added", deviceId: copy.deviceId };
  }
  const enrolled = invited === null || approved
    ? status.enrolled
    : hasNewEnrolledDevice(invited.deviceIds, status.devices);
  if (enrolled) return { kind: "waiting" };
  return approved && !status.pendingEnrollment ? { kind: "connecting" } : null;
}
