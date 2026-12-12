import { invoke } from "@tauri-apps/api/core";
import { translate, type Translate } from "$lib/i18n/translator.svelte";
import { localizedErrorText } from "$lib/i18n/user-errors";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { clearNewVaultDefaultsPending, markNewVaultDefaultsPending, newVaultDefaultsStorage } from "./new-vault-defaults";

export interface VaultInfo {
  path: string;
  databasePath: string;
  vaultId: string;
  displayName: string;
  /** Whether the call that returned this info created the vault, rather than opening one already on disk. */
  created: boolean;
}

let cachedActiveVaultInfo: VaultInfo | null | undefined;

export interface VaultDefaultLocation {
  path: string;
  parentPath: string;
  folderName: string;
  developmentBuild: boolean;
  places: VaultDefaultPlaces;
}

/**
 * The folder names the operating system gives its usual places, as they are on disk rather than in the app's language;
 * `null` where the platform has no such place. The home folder is left out because its name is the user's account.
 */
export interface VaultDefaultPlaces {
  desktop: string | null;
  downloads: string | null;
  pictures: string | null;
}

/**
 * How this app holds its active vault against other Ganbaru apps: `exclusive` when the vault lock is held, `unsupported` when the file system cannot lock so another app cannot be detected, and `notHeld` before any vault opens.
 */
export type VaultLockStatus = "notHeld" | "exclusive" | "unsupported";

const VAULT_LOCK_STATUSES: readonly VaultLockStatus[] = ["notHeld", "exclusive", "unsupported"];

/** Lowercase text of the native error raised when another Ganbaru app holds the vault lock. */
const VAULT_OPEN_ELSEWHERE_MESSAGE = "this vault is open in another ganbaru app";

/** Lowercase text of the native error raised when a synced phone restores another vault. */
const ENROLLED_ANDROID_RESTORE_MESSAGE = "remove it from sync before restoring another vault";

/** Lowercase text of the native error raised when a synced phone starts a new vault after losing its database. */
const ENROLLED_ANDROID_NEW_VAULT_MESSAGE = "remove it from sync before starting a new vault";

/** Lowercase text of the native error raised when a rollback would rewind a live anchor. */
const ANCHOR_ROLLBACK_MESSAGE = "the rollback copy is behind its authorization head";

/** Lowercase text of the native error raised when a vault that held data opens without its database. */
const LOST_DATABASE_MESSAGE = "held data but its database is missing or empty";

/**
 * Validates the native vault lock status.
 *
 * @param value Untrusted command response.
 * @returns The lock status.
 * @throws When the response is not a known status.
 */
export function parseVaultLockStatus(value: unknown): VaultLockStatus {
  const status = VAULT_LOCK_STATUSES.find((candidate) => candidate === value);
  if (!status) throw new Error("vault lock status response is invalid");
  return status;
}

export type VaultErrorAction =
  | "startup"
  | "default"
  | "change"
  | "import"
  | "backup"
  | "restore"
  | "general";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readString(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value : null;
}

function readBoolean(value: unknown): boolean | null {
  return typeof value === "boolean" ? value : null;
}

function readNonNegativeInteger(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function parseVaultInfo(value: unknown): VaultInfo {
  if (!isRecord(value)) throw new Error("vault info response is not an object");
  const path = readString(value.path);
  const databasePath = readString(value.databasePath);
  const vaultId = readString(value.vaultId);
  const displayName = readString(value.displayName);
  const created = readBoolean(value.created);
  if (!path || !databasePath || !vaultId || !displayName || created === null) {
    throw new Error("vault info response is incomplete");
  }
  return { path, databasePath, vaultId, displayName, created };
}

function parseVaultDefaultLocation(value: unknown): VaultDefaultLocation {
  if (!isRecord(value)) throw new Error("default folder response is not an object");
  const path = readString(value.path);
  const parentPath = readString(value.parentPath);
  const folderName = readString(value.folderName);
  const developmentBuild = readBoolean(value.developmentBuild);
  if (!path || !parentPath || !folderName || developmentBuild === null || !isRecord(value.places)) {
    throw new Error("default folder response is incomplete");
  }
  const places: VaultDefaultPlaces = {
    desktop: readString(value.places.desktop),
    downloads: readString(value.places.downloads),
    pictures: readString(value.places.pictures),
  };
  return { path, parentPath, folderName, developmentBuild, places };
}

function parseOptionalVaultInfo(value: unknown): VaultInfo | null {
  return value === null ? null : parseVaultInfo(value);
}

function activateVaultInfo(info: VaultInfo): VaultInfo;
function activateVaultInfo(info: VaultInfo | null): VaultInfo | null;
function activateVaultInfo(info: VaultInfo | null): VaultInfo | null {
  cachedActiveVaultInfo = info;
  setActiveVaultIdentity(info?.vaultId ?? null);
  // A vault created just now starts with default tags and playlists, which the app creates once its language is set.
  if (info?.created) markNewVaultDefaultsPending(newVaultDefaultsStorage(), info.vaultId);
  return info;
}

/**
 * Moves the active vault's database into a restorable rollback copy and quits the app. The vault starts over like a new
 * one, so it gets the default content again.
 */
export async function resetLocalData(): Promise<void> {
  const vaultId = (await getActiveVaultInfo())?.vaultId;
  const storage = newVaultDefaultsStorage();
  if (vaultId) markNewVaultDefaultsPending(storage, vaultId);
  try {
    await invoke<void>("reset_database");
  } catch (error) {
    if (vaultId) clearNewVaultDefaultsPending(storage, vaultId);
    throw error;
  }
}

function errorMessage(value: unknown, t: Translate): string {
  const message = value instanceof Error ? value.message : String(value);
  const trimmed = message.trim();
  return trimmed === "" ? t("dataFolderError.unknown") : trimmed;
}

function containsAny(value: string, needles: readonly string[]): boolean {
  return needles.some((needle) => value.includes(needle));
}

function fallbackForAction(
  action: VaultErrorAction,
  t: Translate,
): string {
  switch (action) {
    case "startup":
      return t("dataFolderError.startup");
    case "default":
      return t("dataFolderError.default");
    case "change":
      return t("dataFolderError.change");
    case "import":
      return t("dataFolderError.import");
    case "backup":
      return t("dataFolderError.backup");
    case "restore":
      return t("dataFolderError.restore");
    case "general":
      return t("dataFolderError.general");
  }
}

/**
 * Whether a vault command refused a vault whose marker records data while its database is missing or empty.
 *
 * @param error - Thrown or rejected value from a vault command.
 * @returns True for that refusal, which only restoring data into the vault can clear.
 */
export function isLostVaultDatabaseError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return message.toLowerCase().includes(LOST_DATABASE_MESSAGE);
}

/**
 * The localized message for a failed vault action. Native text is only matched, never shown.
 *
 * @param error - Thrown or rejected value from a vault command.
 * @param action - The vault action that failed, which picks the generic fallback.
 * @param t - Translator.
 * @returns Localized guidance for the failure.
 */
export function formatVaultError(
  error: unknown,
  action: VaultErrorAction = "general",
  t: Translate = translate,
): string {
  const localized = localizedErrorText(error);
  if (localized) return localized;
  const lower = errorMessage(error, t).toLowerCase();

  if (lower.includes(VAULT_OPEN_ELSEWHERE_MESSAGE)) {
    return t("dataFolderError.openElsewhere");
  }

  if (lower.includes(ENROLLED_ANDROID_NEW_VAULT_MESSAGE)) {
    return t("dataFolderError.enrolledAndroidNewVault");
  }
  if (lower.includes(ENROLLED_ANDROID_RESTORE_MESSAGE)) {
    return t("dataFolderError.enrolledAndroid");
  }

  if (lower.includes(ANCHOR_ROLLBACK_MESSAGE)) {
    return t("dataFolderError.anchorRollback");
  }

  if (isLostVaultDatabaseError(error)) {
    return t("dataFolderError.lostDatabase");
  }

  if (
    containsAny(lower, [
      "permission denied",
      "access is denied",
      "operation not permitted",
      "os error 13",
    ])
  ) {
    return t("dataFolderError.permission");
  }

  if (
    containsAny(lower, [
      "file is not a database",
      "database disk image is malformed",
      "run database migrations",
      "pragma foreign_keys",
      "pragma journal_mode",
      "pragma busy_timeout",
      "pragma synchronous",
      "pragma optimize",
    ])
  ) {
    return t("dataFolderError.database");
  }

  if (lower.includes("selected folder is not empty and is not a ganbaru folder")) {
    if (action === "default") {
      return t("dataFolderError.defaultNotValid");
    }
    return t("dataFolderError.folderNotEmpty");
  }

  if (lower.includes("read ganbaru folder marker")) {
    return t("dataFolderError.missingMarker");
  }

  if (lower.includes("parse ganbaru folder marker")) {
    return t("dataFolderError.damagedMarker");
  }

  if (containsAny(lower, ["unsupported ganbaru folder schema version", "written by a newer version of ganbaru"])) {
    return t("dataFolderError.newerSchema");
  }

  if (lower.includes("selected folder is not a ganbaru folder")) {
    return t("dataFolderError.notGanbaruFolder");
  }

  if (
    containsAny(lower, [
      "failed to inspect ganbaru folder path",
      "canonicalize ganbaru folder path",
      "no such file",
      "not found",
    ])
  ) {
    return t("dataFolderError.notFound");
  }

  return fallbackForAction(action, t);
}

export async function getActiveVaultInfo(): Promise<VaultInfo | null> {
  return activateVaultInfo(parseOptionalVaultInfo(await invoke<unknown>("vault_active_info")));
}

/** Returns the active vault information most recently validated by the native runtime. */
export function getCachedActiveVaultInfo(): VaultInfo | null | undefined {
  return cachedActiveVaultInfo;
}

/**
 * Reads how this app holds its active vault against other Ganbaru apps.
 *
 * @returns The validated lock status.
 */
export async function getVaultLockStatus(): Promise<VaultLockStatus> {
  return parseVaultLockStatus(await invoke<unknown>("vault_lock_status"));
}

export async function getDefaultVaultLocation(): Promise<VaultDefaultLocation> {
  return parseVaultDefaultLocation(await invoke<unknown>("vault_default_location"));
}

export async function useDefaultVault(): Promise<VaultInfo> {
  return activateVaultInfo(parseVaultInfo(await invoke<unknown>("vault_use_default")));
}

export async function pickCreateVault(): Promise<VaultInfo | null> {
  const info = parseOptionalVaultInfo(await invoke<unknown>("vault_pick_create"));
  return info ? activateVaultInfo(info) : null;
}

export async function pickOpenVault(): Promise<VaultInfo | null> {
  const info = parseOptionalVaultInfo(await invoke<unknown>("vault_pick_open"));
  return info ? activateVaultInfo(info) : null;
}

export async function revealActiveVault(): Promise<void> {
  await invoke("vault_reveal_active");
}

/** Why a rollback was kept: a data reset or restore, a snapshot copy that replaced the vault, or an upgrade. */
export type DatabaseRollbackOrigin = "reset" | "replacement" | "upgrade";

/** A device-local copy of earlier vault data that can be restored. */
export interface DatabaseRollback {
  id: string;
  createdAt: string;
  sizeBytes: number;
  origin: DatabaseRollbackOrigin;
  /** The snapshot copy that replaced this copy held drastically less data. */
  flagged: boolean;
  /** The user dismissed the flagged notice; the copy stays restorable. */
  dismissed: boolean;
}

/** A kept copy whose retention record cannot be read, so it is never restored or removed. */
export interface UnreadableDatabaseRollback {
  id: string;
  createdAt: string;
  sizeBytes: number;
}

/** Every kept copy of the active vault, newest first, split by whether it can be read. */
export interface DatabaseRollbackListing {
  restorable: DatabaseRollback[];
  unreadable: UnreadableDatabaseRollback[];
}

function readRollbackOrigin(value: unknown): DatabaseRollbackOrigin | null {
  return value === "reset" || value === "replacement" || value === "upgrade" ? value : null;
}

function readUnreadableRollback(entry: unknown): UnreadableDatabaseRollback {
  if (!isRecord(entry)) throw new Error("database rollback entry is not an object");
  const id = readString(entry.id);
  const createdAt = readString(entry.createdAt);
  const sizeBytes = readNonNegativeInteger(entry.sizeBytes);
  if (!id || !createdAt || Number.isNaN(Date.parse(createdAt)) || sizeBytes === null) {
    throw new Error("database rollback entry is incomplete");
  }
  return { id, createdAt, sizeBytes };
}

function readRestorableRollback(entry: unknown): DatabaseRollback {
  if (!isRecord(entry)) throw new Error("database rollback entry is not an object");
  const { id, createdAt, sizeBytes } = readUnreadableRollback(entry);
  const origin = readRollbackOrigin(entry.origin);
  const flagged = readBoolean(entry.flagged);
  const dismissed = readBoolean(entry.dismissed);
  if (origin === null || flagged === null || dismissed === null) {
    throw new Error("database rollback entry is incomplete");
  }
  return { id, createdAt, sizeBytes, origin, flagged, dismissed };
}

function readRollbackList<T>(value: unknown, read: (entry: unknown) => T): T[] {
  if (!Array.isArray(value)) throw new Error("database rollback response is not a list");
  return value.map(read);
}

/**
 * Validates the native rollback listing.
 *
 * @param value - Untrusted `vault_database_rollbacks` response.
 * @returns Restorable and unreadable copies, each newest first, as Rust ordered them.
 */
export function parseDatabaseRollbacks(value: unknown): DatabaseRollbackListing {
  if (!isRecord(value)) throw new Error("database rollback response is not an object");
  return {
    restorable: readRollbackList(value.restorable, readRestorableRollback),
    unreadable: readRollbackList(value.unreadable, readUnreadableRollback),
  };
}

/** Reports flagged rollbacks whose notice the user has not dismissed, newest first. */
export function pendingFlaggedRollbacks(rollbacks: readonly DatabaseRollback[]): DatabaseRollback[] {
  return rollbacks.filter((rollback) => rollback.flagged && !rollback.dismissed);
}

/** Hides the flagged notice of a rollback; the copy stays restorable until retention prunes it. */
export async function dismissDatabaseRollback(id: string): Promise<void> {
  await invoke("vault_dismiss_database_rollback", { id });
}

/** Lists device-local copies kept by data resets, restores, and snapshot copy replacements. */
export async function listDatabaseRollbacks(): Promise<DatabaseRollbackListing> {
  return parseDatabaseRollbacks(await invoke<unknown>("vault_database_rollbacks"));
}

/** Restores a kept database copy; the current database is kept as a new copy. Restart afterwards. */
export async function restoreDatabaseRollback(id: string): Promise<void> {
  await invoke("vault_restore_database_rollback", { id });
}

/** A backup of a vault that a first snapshot copy replaced on this Android device. */
export interface ReplacedVaultBackup {
  id: string;
  /** The replaced vault's name, when its marker could be read from the backup. */
  displayName: string | null;
  replacedAtMs: number;
  sizeBytes: number;
}

/**
 * Validates the native listing of replaced vault backups.
 *
 * @param value - Untrusted `vault_replaced_backups` response.
 * @returns Backups newest first, as Rust ordered them.
 */
export function parseReplacedVaultBackups(value: unknown): ReplacedVaultBackup[] {
  if (!Array.isArray(value)) throw new Error("replaced vault backup response is not a list");
  return value.map((entry: unknown) => {
    if (!isRecord(entry)) throw new Error("replaced vault backup entry is not an object");
    const id = readString(entry.id);
    const rawDisplayName: unknown = entry.displayName ?? null;
    const displayName = rawDisplayName === null ? null : readString(rawDisplayName);
    const replacedAtMs = readNonNegativeInteger(entry.replacedAtMs);
    const sizeBytes = readNonNegativeInteger(entry.sizeBytes);
    if (
      !id
      || (rawDisplayName !== null && displayName === null)
      || replacedAtMs === null
      || sizeBytes === null
    ) {
      throw new Error("replaced vault backup entry is incomplete");
    }
    return { id, displayName, replacedAtMs, sizeBytes };
  });
}

/** Lists the backups Android keeps of vaults that a first snapshot copy replaced. */
export async function listReplacedVaultBackups(): Promise<ReplacedVaultBackup[]> {
  return parseReplacedVaultBackups(await invoke<unknown>("vault_replaced_backups"));
}

/**
 * Saves one replaced vault backup to Downloads as an encrypted backup that the recovery kit of the vault in use opens.
 *
 * @param id - Identifier from {@link listReplacedVaultBackups}.
 * @returns The saved file name, or a refusal when the vault in use has no recovery kit.
 */
export async function exportReplacedVaultBackup(id: string): Promise<BackupSaveOutcome> {
  return parseBackupSaveOutcome(await invoke<unknown>("vault_export_replaced_backup", { id }));
}

/** Deletes one replaced vault backup from this device. */
export async function deleteReplacedVaultBackup(id: string): Promise<void> {
  await invoke("vault_delete_replaced_backup", { id });
}

/** A whole vault folder this Android device kept beside the vault in use instead of deleting it. */
export interface KeptVaultFolder {
  id: string;
  /** The kept vault's name, when its marker is readable. */
  displayName: string | null;
  keptAtMs: number;
  sizeBytes: number;
}

/**
 * Validates the native listing of kept vault folders.
 *
 * @param value - Untrusted `vault_kept_folders` response.
 * @returns Folders newest first, as Rust ordered them.
 */
export function parseKeptVaultFolders(value: unknown): KeptVaultFolder[] {
  if (!Array.isArray(value)) throw new Error("kept vault folder response is not a list");
  return value.map((entry: unknown) => {
    if (!isRecord(entry)) throw new Error("kept vault folder entry is not an object");
    const id = readString(entry.id);
    const rawDisplayName: unknown = entry.displayName ?? null;
    const displayName = rawDisplayName === null ? null : readString(rawDisplayName);
    const keptAtMs = readNonNegativeInteger(entry.keptAtMs);
    const sizeBytes = readNonNegativeInteger(entry.sizeBytes);
    if (!id || (rawDisplayName !== null && displayName === null) || keptAtMs === null || sizeBytes === null) {
      throw new Error("kept vault folder entry is incomplete");
    }
    return { id, displayName, keptAtMs, sizeBytes };
  });
}

/** Lists the whole vault folders Android keeps beside the vault in use. */
export async function listKeptVaultFolders(): Promise<KeptVaultFolder[]> {
  return parseKeptVaultFolders(await invoke<unknown>("vault_kept_folders"));
}

/**
 * Sets the vault whose database is lost aside, whole, and starts a new empty vault in its place. A phone synced with other
 * devices is refused, as is a vault whose database is still there.
 *
 * @returns The new vault.
 */
export async function startNewVaultAfterLostDatabase(): Promise<VaultInfo> {
  return activateVaultInfo(parseVaultInfo(await invoke<unknown>("vault_start_new_after_lost_database")));
}

/**
 * Puts a kept vault folder back in place of the vault in use, which is kept whole as another kept folder. A phone
 * synced with other devices is refused.
 *
 * @param id - The kept folder's identifier from {@link listKeptVaultFolders}.
 * @returns The vault now in use.
 */
export async function putBackKeptVaultFolder(id: string): Promise<VaultInfo> {
  return activateVaultInfo(parseVaultInfo(await invoke<unknown>("vault_put_back_kept_folder", { id })));
}

/** Why the app did not write or restore an encrypted backup. */
export type BackupRefusal =
  | "noRecoveryKit"
  | "notBackup"
  | "unsupportedVersion"
  | "damaged"
  | "kitRequired"
  | "wrongKit"
  | "invalidKit"
  | "enrolledAndroid"
  | "expired";

const BACKUP_REFUSALS: readonly BackupRefusal[] = [
  "noRecoveryKit",
  "notBackup",
  "unsupportedVersion",
  "damaged",
  "kitRequired",
  "wrongKit",
  "invalidKit",
  "enrolledAndroid",
  "expired",
];

/** What writing an encrypted backup did. */
export type BackupSaveOutcome =
  | { kind: "cancelled" }
  | { kind: "saved"; fileName: string }
  | { kind: "refused"; reason: BackupRefusal };

/** What inspecting a picked backup found. The file stays held behind `token`. */
export type BackupInspection =
  | { kind: "cancelled" }
  | { kind: "refused"; reason: BackupRefusal }
  | { kind: "ready"; token: string; needsKit: boolean };

/** How a restore placed the backup: over the active vault, or as a new vault of its own. */
export type RestorePlacement = "inPlace" | "independentCopy";

/** What restoring an inspected backup did. */
export type BackupRestoreOutcome =
  | { kind: "cancelled" }
  | { kind: "refused"; reason: BackupRefusal }
  | { kind: "restored"; vault: VaultInfo; placement: RestorePlacement };

function readBackupRefusal(value: unknown): BackupRefusal {
  const reason = BACKUP_REFUSALS.find((candidate) => candidate === value);
  if (!reason) throw new Error("backup refusal is unknown");
  return reason;
}

/**
 * Validates the native response of a backup save.
 *
 * @param value - Untrusted `vault_backup_to_file` or `vault_backup_to_downloads` response.
 * @returns The typed outcome.
 */
export function parseBackupSaveOutcome(value: unknown): BackupSaveOutcome {
  if (!isRecord(value)) throw new Error("backup response is not an object");
  switch (value.kind) {
    case "cancelled":
      return { kind: "cancelled" };
    case "refused":
      return { kind: "refused", reason: readBackupRefusal(value.reason) };
    case "saved": {
      const fileName = readString(value.fileName);
      if (!fileName) throw new Error("backup response is incomplete");
      return { kind: "saved", fileName };
    }
    default:
      throw new Error("backup response kind is unknown");
  }
}

/**
 * Validates the native response of a backup inspection.
 *
 * @param value - Untrusted `vault_inspect_backup` response.
 * @returns The typed inspection.
 */
export function parseBackupInspection(value: unknown): BackupInspection {
  if (!isRecord(value)) throw new Error("backup inspection is not an object");
  switch (value.kind) {
    case "cancelled":
      return { kind: "cancelled" };
    case "refused":
      return { kind: "refused", reason: readBackupRefusal(value.reason) };
    case "ready": {
      const token = readString(value.token);
      const needsKit = readBoolean(value.needsKit);
      if (!token || needsKit === null) throw new Error("backup inspection is incomplete");
      return { kind: "ready", token, needsKit };
    }
    default:
      throw new Error("backup inspection kind is unknown");
  }
}

/**
 * Validates the native response of a backup restore.
 *
 * @param value - Untrusted `vault_restore_backup` response.
 * @returns The typed outcome.
 */
export function parseBackupRestoreOutcome(value: unknown): BackupRestoreOutcome {
  if (!isRecord(value)) throw new Error("backup restore response is not an object");
  switch (value.kind) {
    case "cancelled":
      return { kind: "cancelled" };
    case "refused":
      return { kind: "refused", reason: readBackupRefusal(value.reason) };
    case "restored": {
      const placement = value.placement;
      if (placement !== "inPlace" && placement !== "independentCopy") {
        throw new Error("backup restore placement is unknown");
      }
      return { kind: "restored", vault: parseVaultInfo(value.vault), placement };
    }
    default:
      throw new Error("backup restore response kind is unknown");
  }
}

/** Writes an encrypted backup of the active vault to a file the user picks on a desktop. */
export async function backupVaultToFile(): Promise<BackupSaveOutcome> {
  return parseBackupSaveOutcome(await invoke<unknown>("vault_backup_to_file"));
}

/** Writes an encrypted backup of the active Android vault to Downloads. */
export async function backupActiveVault(): Promise<BackupSaveOutcome> {
  return parseBackupSaveOutcome(await invoke<unknown>("vault_backup_to_downloads"));
}

/** Lets the user pick a backup file and reports whether it can be restored here. */
export async function inspectVaultBackup(): Promise<BackupInspection> {
  return parseBackupInspection(await invoke<unknown>("vault_inspect_backup"));
}

/**
 * Restores the inspected backup held behind `token`, activating the restored vault.
 *
 * @param token - Token from a ready inspection.
 * @param kit - Recovery kit code, or `null` to open the backup with this device's keys.
 * @returns The restore outcome.
 */
export async function restoreInspectedBackup(
  token: string,
  kit: string | null,
): Promise<BackupRestoreOutcome> {
  const outcome = parseBackupRestoreOutcome(
    await invoke<unknown>("vault_restore_backup", { token, kit }),
  );
  if (outcome.kind !== "restored") return outcome;
  return { ...outcome, vault: activateVaultInfo(outcome.vault) };
}

/**
 * Restores one replaced vault kept on this Android phone in place of the active vault,
 * activating the restored vault.
 *
 * @param id - Identifier from {@link listReplacedVaultBackups}.
 * @returns The restore outcome; a phone synced with other devices is refused.
 */
export async function restoreReplacedVaultBackup(id: string): Promise<BackupRestoreOutcome> {
  const outcome = parseBackupRestoreOutcome(
    await invoke<unknown>("vault_restore_replaced_backup", { id }),
  );
  if (outcome.kind !== "restored") return outcome;
  return { ...outcome, vault: activateVaultInfo(outcome.vault) };
}
