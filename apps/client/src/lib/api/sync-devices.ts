import { invoke } from "@tauri-apps/api/core";

export interface PairingQrMatrix {
  width: number;
  modules: boolean[];
}

export interface PairingInvitation {
  invitation: string;
  qr: PairingQrMatrix;
  endpoint: string;
  expiresAtMs: number;
  networkAccess?: DesktopNetworkAccess;
}

export type DesktopNetworkAccessState =
  | "notRequired"
  | "authorizationRequired"
  | "granted"
  | "manualActionRequired"
  | "networkConfirmationRequired";

export interface DesktopNetworkAccess {
  state: DesktopNetworkAccessState;
}

export interface PairingStatus {
  deviceId: string;
  enrolled: boolean;
  /** Whether the vault syncs through a server without a LAN enrollment. */
  serverSync: boolean;
  devices: EnrolledDevice[];
  peerDeviceId: string | null;
  peerLabel: string | null;
  coordinatorEndpoint: string | null;
  vaultId: string | null;
  revokedByCoordinator: boolean;
  replicaReady: boolean;
  canInvite: boolean;
  untouchedStarterVault: boolean;
  /** Whether this device lost its sync network key and a vault still needs the identity. */
  identityLost: boolean;
  /** A device waiting for this coordinator to approve it; absent where this platform cannot host enrollment. */
  pendingEnrollment?: PendingEnrollment | null;
  /** The latest vault copy a device confirmed it opened; absent where this platform cannot host enrollment. */
  lastCompletedCopy?: CompletedCopy | null;
  networkAccess?: DesktopNetworkAccess;
}

/** A vault copy this coordinator sent and the receiving device opened. */
export interface CompletedCopy {
  deviceId: string;
  transferId: string;
}

/** An enrolling device, shown with the code it also shows so the user can compare them. */
export interface PendingEnrollment {
  requestId: string;
  deviceLabel: string;
  deviceKind: EnrolledDevice["kind"];
  code: string;
}

export interface EnrolledDevice {
  deviceId: string;
  label: string | null;
  isCoordinator: boolean;
  kind: "computer" | "phone" | "unknown";
}

let cachedPairingStatus: PairingStatus | undefined;
let cachedSuggestedDeviceName: string | undefined;

/** Result of copying the synced vault to this device. */
export interface VaultBootstrapOutcome {
  /** The transfer that delivered the copy, or `null` when nothing was received. */
  transferId: string | null;
  /** Whether the received copy is now the vault in use. */
  activated: boolean;
  /** Whether another copy was already being received, so this request did nothing. */
  inProgress: boolean;
}

/** Whether a snapshot bootstrap is not needed, still required after enrollment, or running. */
export type VaultBootstrapState = "none" | "required" | "running";

/** Sync status of this device, derived from pairing and receiver state only. */
export interface SyncDeviceStatus {
  /** Whether this device is pinned to a coordinator or coordinates enrolled devices. */
  enrolled: boolean;
  /** The coordinator of the enrollment: the pinned coordinator, or this desktop when it coordinates. */
  coordinatorDeviceId: string | null;
  bootstrap: VaultBootstrapState;
}

const BOOTSTRAP_STATES: readonly VaultBootstrapState[] = ["none", "required", "running"];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Validates a native QR module grid; pairing invitations and contact cards share the shape. */
export function parseQrMatrix(value: unknown): PairingQrMatrix {
  if (!isRecord(value) || !Number.isSafeInteger(value.width) || !Array.isArray(value.modules)) {
    throw new Error("Invalid pairing QR matrix response");
  }
  const width = value.width as number;
  if (
    width <= 0 ||
    width > 177 ||
    value.modules.length !== width * width ||
    !value.modules.every((module) => typeof module === "boolean")
  ) {
    throw new Error("Invalid pairing QR matrix response");
  }
  return { width, modules: value.modules as boolean[] };
}

function nullableString(value: unknown, label: string): string | null {
  if (value === null || typeof value === "string") return value;
  throw new Error(`Invalid ${label} response`);
}

function parseInvitation(value: unknown): PairingInvitation {
  if (
    !isRecord(value) ||
    typeof value.invitation !== "string" ||
    typeof value.endpoint !== "string" ||
    typeof value.expiresAtMs !== "number"
  ) {
    throw new Error("Invalid pairing invitation response");
  }
  return {
    invitation: value.invitation,
    qr: parseQrMatrix(value.qr),
    endpoint: value.endpoint,
    expiresAtMs: value.expiresAtMs,
    networkAccess: value.networkAccess === undefined
      ? undefined
      : parseDesktopNetworkAccess(value.networkAccess),
  };
}

function parseDesktopNetworkAccess(value: unknown): DesktopNetworkAccess {
  if (
    !isRecord(value)
    || ![
      "notRequired",
      "authorizationRequired",
      "granted",
      "manualActionRequired",
      "networkConfirmationRequired",
    ].includes(value.state as string)
  ) {
    throw new Error("Invalid desktop network access response");
  }
  return { state: value.state as DesktopNetworkAccessState };
}

const DEVICE_KINDS: readonly EnrolledDevice["kind"][] = ["computer", "phone", "unknown"];

function isDeviceKind(value: unknown): value is EnrolledDevice["kind"] {
  return DEVICE_KINDS.includes(value as EnrolledDevice["kind"]);
}

function parseCompletedCopy(value: unknown): CompletedCopy | null {
  if (value === null) return null;
  if (!isRecord(value) || typeof value.deviceId !== "string" || typeof value.transferId !== "string") {
    throw new Error("Invalid completed copy response");
  }
  return { deviceId: value.deviceId, transferId: value.transferId };
}

function parsePendingEnrollment(value: unknown): PendingEnrollment | null {
  if (value === null) return null;
  if (
    !isRecord(value)
    || typeof value.requestId !== "string"
    || typeof value.deviceLabel !== "string"
    || !isDeviceKind(value.deviceKind)
    || typeof value.code !== "string"
  ) {
    throw new Error("Invalid pending enrollment response");
  }
  return {
    requestId: value.requestId,
    deviceLabel: value.deviceLabel,
    deviceKind: value.deviceKind,
    code: value.code,
  };
}

function parseStatus(value: unknown): PairingStatus {
  if (
    !isRecord(value) ||
    typeof value.deviceId !== "string" ||
    typeof value.enrolled !== "boolean" ||
    typeof value.serverSync !== "boolean" ||
    !Array.isArray(value.devices) ||
    typeof value.revokedByCoordinator !== "boolean" ||
    typeof value.replicaReady !== "boolean"
    || typeof value.canInvite !== "boolean"
    || typeof value.untouchedStarterVault !== "boolean"
    || typeof value.identityLost !== "boolean"
  ) {
    throw new Error("Invalid pairing status response");
  }
  const devices = value.devices.map((device, index) => {
    if (
      !isRecord(device)
      || typeof device.deviceId !== "string"
      || (device.label !== null && typeof device.label !== "string")
      || typeof device.isCoordinator !== "boolean"
      || !isDeviceKind(device.kind)
    ) {
      throw new Error(`Invalid enrolled device ${index + 1} response`);
    }
    return {
      deviceId: device.deviceId,
      label: device.label as string | null,
      isCoordinator: device.isCoordinator,
      kind: device.kind,
    };
  });
  return {
    deviceId: value.deviceId,
    enrolled: value.enrolled,
    serverSync: value.serverSync,
    devices,
    peerDeviceId: nullableString(value.peerDeviceId, "peer device id"),
    peerLabel: nullableString(value.peerLabel, "peer label"),
    coordinatorEndpoint: nullableString(value.coordinatorEndpoint, "coordinator endpoint"),
    vaultId: nullableString(value.vaultId, "vault id"),
    revokedByCoordinator: value.revokedByCoordinator,
    replicaReady: value.replicaReady,
    canInvite: value.canInvite,
    untouchedStarterVault: value.untouchedStarterVault,
    identityLost: value.identityLost,
    pendingEnrollment: value.pendingEnrollment === undefined
      ? undefined
      : parsePendingEnrollment(value.pendingEnrollment),
    lastCompletedCopy: value.lastCompletedCopy === undefined
      ? undefined
      : parseCompletedCopy(value.lastCompletedCopy),
    networkAccess: value.networkAccess === undefined
      ? undefined
      : parseDesktopNetworkAccess(value.networkAccess),
  };
}

function parseBootstrapOutcome(value: unknown): VaultBootstrapOutcome {
  if (
    !isRecord(value) ||
    typeof value.activated !== "boolean" ||
    typeof value.inProgress !== "boolean" ||
    (value.transferId !== null && typeof value.transferId !== "string")
  ) {
    throw new Error("Invalid vault bootstrap response");
  }
  return {
    transferId: value.transferId as string | null,
    activated: value.activated,
    inProgress: value.inProgress,
  };
}

function isBootstrapState(value: unknown): value is VaultBootstrapState {
  return BOOTSTRAP_STATES.includes(value as VaultBootstrapState);
}

/**
 * Validates the native sync device status.
 *
 * @param value Untrusted `sync_device_status` response.
 * @returns The sync device status.
 * @throws When the response is incomplete or inconsistent.
 */
function parseDeviceStatus(value: unknown): SyncDeviceStatus {
  if (
    !isRecord(value)
    || typeof value.enrolled !== "boolean"
    || (value.coordinatorDeviceId !== null && typeof value.coordinatorDeviceId !== "string")
    || !isBootstrapState(value.bootstrap)
  ) {
    throw new Error("Invalid sync device status response");
  }
  const coordinatorDeviceId = value.coordinatorDeviceId as string | null;
  if (value.enrolled !== (coordinatorDeviceId !== null)) {
    throw new Error("Invalid sync device status response");
  }
  return { enrolled: value.enrolled, coordinatorDeviceId, bootstrap: value.bootstrap };
}

/** Creates a short-lived single-use invitation on the desktop coordinator. */
export async function createPairingInvitation(): Promise<PairingInvitation> {
  return parseInvitation(await invoke<unknown>("sync_create_pairing_invitation"));
}

/** Requests narrowly scoped Linux firewall access for adding a phone. */
export async function grantDesktopNetworkAccess(): Promise<DesktopNetworkAccess> {
  return parseDesktopNetworkAccess(
    await invoke<unknown>("sync_grant_network_access"),
  );
}

/** Removes Linux firewall rules previously created by Ganbaru. */
export async function revokeDesktopNetworkAccess(): Promise<DesktopNetworkAccess> {
  return parseDesktopNetworkAccess(
    await invoke<unknown>("sync_revoke_network_access"),
  );
}

/** Decodes a bounded grayscale camera frame into an authenticated invitation. */
export async function decodePairingQr(
  width: number,
  height: number,
  luma: Uint8Array,
): Promise<string> {
  const value = await invoke<unknown>("sync_decode_pairing_qr", {
    width,
    height,
    luma: Array.from(luma),
  });
  if (typeof value !== "string") throw new Error("Invalid pairing QR response");
  return value;
}

/** Enrolls this device using the coordinator identity pinned by the QR code. */
export function enrollWithDesktop(
  invitation: string,
  deviceLabel: string,
): Promise<void> {
  return invoke("sync_enroll", { invitation, deviceLabel });
}

/** Returns the code this device shows while it enrolls; the coordinator shows the same code. */
export async function readEnrollmentCode(invitation: string): Promise<string> {
  const value = await invoke<unknown>("sync_enrollment_code", { invitation });
  if (typeof value !== "string" || value.length === 0) {
    throw new Error("Invalid enrollment code response");
  }
  return value;
}

/** Approves or declines the device waiting on this coordinator. */
export function respondToEnrollment(requestId: string, approve: boolean): Promise<void> {
  return invoke("sync_respond_enrollment", { requestId, approve });
}

/** Returns a stable human-readable label for this device when it enrolls. */
export async function readSuggestedDeviceName(): Promise<string> {
  const value = await invoke<unknown>("sync_suggested_device_name");
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error("Invalid device label response");
  }
  cachedSuggestedDeviceName = value;
  return value;
}

/** Returns the most recently read suggested device name without native work. */
export function getCachedSuggestedDeviceName(): string | undefined {
  return cachedSuggestedDeviceName;
}

/** Reads device-local enrollment and coordinator status. */
export async function readPairingStatus(): Promise<PairingStatus> {
  const status = parseStatus(await invoke<unknown>("sync_pairing_status"));
  cachedPairingStatus = status;
  return status;
}

/** Returns the most recently validated enrollment status without native work. */
export function getCachedPairingStatus(): PairingStatus | undefined {
  return cachedPairingStatus;
}

/**
 * Copies the synced vault to this device: the first copy after enrollment, or a fresh copy that
 * replaces the vault in use.
 *
 * @returns The validated outcome of the copy.
 */
export async function requestVaultBootstrap(): Promise<VaultBootstrapOutcome> {
  return parseBootstrapOutcome(await invoke<unknown>("sync_request_snapshot"));
}

/**
 * Reads the setup code an anchor server printed as a QR code from a bounded grayscale camera frame.
 *
 * @returns The setup code in the text form a person can paste.
 */
export async function decodeServerSetupQr(
  width: number,
  height: number,
  luma: Uint8Array,
): Promise<string> {
  const value = await invoke<unknown>("sync_decode_server_qr", {
    width,
    height,
    luma: Array.from(luma),
  });
  if (typeof value !== "string" || !value.startsWith("ganbaru-anchor:")) {
    throw new Error("Invalid server setup QR response");
  }
  return value;
}

/**
 * On a device that is not enrolled yet, joins the vault an anchor server runs with the setup code it
 * printed. The server enrolls this device as an admin. A desktop copies the vault into a new
 * folder; a phone replaces its vault, backing it up first unless it is the untouched starter vault.
 * It rejects with a waiting message while the server is not the vault's anchor.
 *
 * @returns The validated outcome of the copy.
 */
export async function joinVaultThroughServer(code: string): Promise<VaultBootstrapOutcome> {
  return parseBootstrapOutcome(await invoke<unknown>("sync_join_through_server", { code }));
}

/**
 * On a new device, recovers the vault an anchor server runs with the setup code it printed and
 * the recovery kit, which enrolls this device as an admin and copies the vault here the same way
 * a join does.
 *
 * @returns The validated outcome of the copy.
 */
export async function recoverVaultThroughServer(code: string, kit: string): Promise<VaultBootstrapOutcome> {
  return parseBootstrapOutcome(await invoke<unknown>("sync_recover_through_server", { code, kit }));
}

/**
 * Reads whether this device is enrolled, which device coordinates the enrollment, and whether a vault
 * copy is still required or running.
 *
 * @returns The validated sync device status.
 */
export async function syncDeviceStatus(): Promise<SyncDeviceStatus> {
  return parseDeviceStatus(await invoke<unknown>("sync_device_status"));
}

/**
 * Opens the native folder picker for the first join on a computer. The chosen folder is kept by
 * the native side for the next bootstrap; the result only names it for display, and `null` means
 * the picker was closed and the earlier choice stays.
 */
export async function pickJoinFolder(): Promise<string | null> {
  return nullableString(await invoke<unknown>("sync_pick_join_folder"), "synced vault folder");
}

/** Forgets the chosen folder, so the next first join uses the default location. */
export function resetJoinFolder(): Promise<void> {
  return invoke("sync_reset_join_folder");
}

/** Records that the user entered the app with the starter vault, so joining keeps a backup of it. */
export function releaseStarterVault(): Promise<void> {
  return invoke("vault_release_starter");
}

/** Cancels the currently streaming desktop bundle, leaving resumable staging. */
export function cancelDesktopBundleReceive(): Promise<void> {
  return invoke("sync_cancel_join");
}

/** Removes one enrolled device from this coordinator, or takes this device out of sync with its coordinator. */
export function removeEnrolledDevice(deviceId: string): Promise<void> {
  return invoke("sync_leave", { deviceId });
}

/**
 * Keeps this device's copy as a vault of its own, for when its coordinator is gone for good:
 * this device forgets its coordinator and every enrolled device.
 */
export async function recoverLocalVaultCopy(): Promise<void> {
  await invoke("sync_recover_local_copy");
}
