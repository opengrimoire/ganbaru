import { Channel, invoke } from "@tauri-apps/api/core";
import { readEnum, readNonNegativeSafeInteger, readRecord, readString } from "$lib/utils/readers";

/** Error codes the Android APK updater reports. */
export const MOBILE_UPDATE_ERROR_CODES = [
  "unavailable",
  "busy",
  "invalidVersion",
  "permissionDenied",
  "network",
  "storage",
  "verification",
  "packageMismatch",
  "installFailed",
] as const;

/** Why an APK update failed; `unknown` covers failures without a recognized code. */
export type MobileUpdateErrorCode = (typeof MOBILE_UPDATE_ERROR_CODES)[number] | "unknown";

/** A step the APK update reports while it runs. */
export type MobileUpdateEvent =
  | { readonly kind: "permission" }
  | { readonly kind: "download"; readonly receivedBytes: number; readonly totalBytes: number | null }
  | { readonly kind: "verifying" }
  | { readonly kind: "installing" };

/** How an APK update attempt ended without an error. */
export type MobileUpdateOutcome = "installed" | "cancelled";

const EVENT_KINDS = ["permission", "download", "verifying", "installing"] as const;
const OUTCOMES = ["installed", "cancelled"] as const;

/** A failed APK update with the updater's error code. */
export class MobileUpdateError extends Error {
  readonly code: MobileUpdateErrorCode;

  constructor(code: MobileUpdateErrorCode, message: string) {
    super(message);
    this.name = "MobileUpdateError";
    this.code = code;
  }
}

/**
 * Validate one progress event from the updater channel.
 *
 * @param value Unknown channel payload.
 * @returns The typed event.
 */
export function parseMobileUpdateEvent(value: unknown): MobileUpdateEvent {
  const record = readRecord(value, "update event");
  const kind = readEnum(record.kind, EVENT_KINDS, "update event kind");
  if (kind !== "download") return { kind };
  const receivedBytes = readNonNegativeSafeInteger(record.receivedBytes, "update event receivedBytes");
  const totalBytes = record.totalBytes === undefined || record.totalBytes === null
    ? null
    : readNonNegativeSafeInteger(record.totalBytes, "update event totalBytes");
  return { kind, receivedBytes, totalBytes };
}

/**
 * Validate the result of an install command.
 *
 * @param value Unknown command result.
 * @returns The typed outcome.
 */
export function parseMobileUpdateOutcome(value: unknown): MobileUpdateOutcome {
  return readEnum(value, OUTCOMES, "update outcome");
}

/**
 * Turn a rejected install command into a typed error, keeping a recognized code.
 *
 * @param error The rejection value of the command.
 * @returns The typed error; unrecognized shapes get the `unknown` code.
 */
export function toMobileUpdateError(error: unknown): MobileUpdateError {
  if (error instanceof MobileUpdateError) return error;
  if (typeof error === "object" && error !== null && !Array.isArray(error)) {
    const record = error as Record<string, unknown>;
    const code = (MOBILE_UPDATE_ERROR_CODES as readonly unknown[]).includes(record.code)
      ? (record.code as MobileUpdateErrorCode)
      : "unknown";
    const message = typeof record.message === "string" ? record.message : String(error);
    return new MobileUpdateError(code, message);
  }
  return new MobileUpdateError("unknown", error instanceof Error ? error.message : String(error));
}

/**
 * Whether this installation can download and install updates in the app.
 *
 * @returns False for store builds, debug builds, and platforms without the updater.
 */
export async function loadMobileUpdateAvailability(): Promise<boolean> {
  const record = readRecord(await invoke<unknown>("mobile_update_availability"), "update availability");
  return record.available === true;
}

/**
 * Download, verify, and install release `version` of the Android APK.
 *
 * @param version Release version to install, newer than the installed one.
 * @param onEvent Receives each progress step; malformed steps are dropped.
 * @returns How the attempt ended; a successful update usually replaces the process first.
 * @throws {MobileUpdateError} When the update fails.
 */
export async function installMobileUpdate(
  version: string,
  onEvent: (event: MobileUpdateEvent) => void,
): Promise<MobileUpdateOutcome> {
  const channel = new Channel<unknown>();
  channel.onmessage = (value) => {
    try {
      onEvent(parseMobileUpdateEvent(value));
    } catch (error: unknown) {
      console.warn("Dropped a malformed update event:", error);
    }
  };
  try {
    return parseMobileUpdateOutcome(
      await invoke<unknown>("mobile_update_install", { version: readString(version, "version"), onEvent: channel }),
    );
  } catch (error: unknown) {
    throw toMobileUpdateError(error);
  }
}

/** The page event Android sends when a tap on the update notification brings the running app forward. */
export const MOBILE_UPDATE_NOTICE_TAPPED_EVENT = "ganbaru:update-notice-tapped";

/** The system notification that offers a newer version, with its texts in the app's language. */
export interface MobileUpdateNotice {
  readonly version: string;
  readonly title: string;
  readonly body: string;
  readonly channelName: string;
  readonly channelDescription: string;
}

/**
 * Post the notification for a newer version in place of the one for an older version, or remove it. Android posts each
 * version once, so a notification the person removed does not return.
 *
 * @param notice The offered version, or null when this build is the newest one.
 */
export async function syncMobileUpdateNotice(notice: MobileUpdateNotice | null): Promise<void> {
  await invoke("mobile_update_sync_notice", { notice });
}

/**
 * Whether a tap on the update notification opened the app since the last call.
 *
 * @returns True once per tap.
 */
export async function takeMobileUpdateNoticeTap(): Promise<boolean> {
  return (await invoke<unknown>("mobile_update_take_notice_tap")) === true;
}
