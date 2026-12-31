/**
 * Names the user gave their enrolled devices. Each name is a portable preference keyed by device id, so a rename
 * reaches every device of the vault and renames of different devices never conflict. A device without a name here
 * keeps the label it enrolled with.
 */

import type { SyncDeviceRef } from "$lib/api/sync";
import { configKeyChanged, getConfigKey, onConfigChangedElsewhere, setConfigKey } from "$lib/vault/config";

/** Config branch whose children map device ids to names. */
export const DEVICE_NAMES_CONFIG_KEY = "sync.deviceNames";
/** Largest name in UTF-8 bytes, matching the enrolled label bound of the authorization log. */
export const MAX_DEVICE_NAME_BYTES = 128;

/**
 * Characters that can spoof or hide displayed text, as `is_disallowed_display_character` in `ganbaru-contacts` lists
 * them: control characters, the Arabic letter mark, directional marks, embeddings, overrides and isolates, and
 * invisible separators. Zero-width joiner and non-joiner stay valid.
 */
const DISALLOWED_DISPLAY_CHARACTERS = /[\p{Cc}؜​‎‏‪-‮⁠⁦-⁩﻿]/gu;

/** Device ids mapped to the names the user gave them. */
export type DeviceNames = Readonly<Record<string, string>>;

/** The result of checking a typed name: the name to store, null to clear it, or a refusal. */
export type DeviceNameInput = { ok: true; name: string | null } | { ok: false; reason: "tooLong" };

/**
 * Drops characters that can spoof displayed text, trims the typed name, and checks its length. An empty name clears
 * the custom name.
 *
 * @param value The text the user typed.
 */
export function normalizeDeviceName(value: string): DeviceNameInput {
  const name = value.replace(DISALLOWED_DISPLAY_CHARACTERS, "").trim().replace(/\s+/gu, " ");
  if (name.length === 0) return { ok: true, name: null };
  if (new TextEncoder().encode(name).length > MAX_DEVICE_NAME_BYTES) return { ok: false, reason: "tooLong" };
  return { ok: true, name };
}

/**
 * Keeps the stored names a device may display and drops anything else.
 *
 * @param stored The value read from the config branch.
 */
export function parseDeviceNames(stored: unknown): DeviceNames {
  if (typeof stored !== "object" || stored === null || Array.isArray(stored)) return {};
  const names: Record<string, string> = {};
  for (const [deviceId, name] of Object.entries(stored)) {
    if (typeof name !== "string") continue;
    const input = normalizeDeviceName(name);
    if (input.ok && input.name === name) names[deviceId] = name;
  }
  return names;
}

function loadDeviceNames(): DeviceNames {
  return parseDeviceNames(getConfigKey<unknown>(DEVICE_NAMES_CONFIG_KEY, undefined));
}

let names = $state.raw<DeviceNames>(loadDeviceNames());

onConfigChangedElsewhere((keys) => {
  if (configKeyChanged(keys, DEVICE_NAMES_CONFIG_KEY)) names = loadDeviceNames();
});

/** The names the user gave their devices, read reactively. */
export function deviceNames(): DeviceNames {
  return names;
}

/**
 * Gives a device a name every enrolled device shows, or clears it so the enrolled label shows again.
 *
 * @param deviceId The device to rename.
 * @param name The new name, or null to clear it.
 */
export function setDeviceName(deviceId: string, name: string | null): void {
  const next: Record<string, string> = { ...names };
  if (name === null) delete next[deviceId];
  else next[deviceId] = name;
  names = next;
  setConfigKey(`${DEVICE_NAMES_CONFIG_KEY}.${deviceId}`, name ?? undefined);
}

/**
 * Names the device behind a version or edit.
 *
 * @param device The device reference from the native side.
 * @param ownLabel Label for this device.
 * @param unknownLabel Label for a device whose name is unknown here.
 * @param givenNames Names the user gave their devices, which win over enrolled labels.
 */
export function syncDeviceName(
  device: SyncDeviceRef,
  ownLabel: string,
  unknownLabel: string,
  givenNames: DeviceNames = deviceNames(),
): string {
  if (device.ownDevice) return ownLabel;
  return givenNames[device.deviceId] ?? device.deviceLabel ?? unknownLabel;
}

/**
 * The name a device shows to the other devices: the name the user gave it, else its enrolled label.
 *
 * @param device The device reference from the native side.
 * @param givenNames Names the user gave their devices.
 */
export function syncDeviceGivenName(device: SyncDeviceRef, givenNames: DeviceNames = deviceNames()): string | null {
  return givenNames[device.deviceId] ?? device.deviceLabel;
}

