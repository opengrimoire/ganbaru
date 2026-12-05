const ADD_DEVICE_ONBOARDING_STORAGE_KEY_PREFIX = "ganbaru.add-device-onboarding.v1:";

type ReadableStorage = Pick<Storage, "getItem">;
type WritableStorage = Pick<Storage, "setItem">;

/** Return whether the active vault has completed add device onboarding. */
export function addDeviceOnboardingCompleted(
  storage: ReadableStorage | undefined,
  vaultId: string,
): boolean {
  return storage?.getItem(`${ADD_DEVICE_ONBOARDING_STORAGE_KEY_PREFIX}${vaultId}`) === "complete";
}

/** Persist completion of add device onboarding for the active vault. */
export function completeAddDeviceOnboarding(storage: WritableStorage, vaultId: string): void {
  storage.setItem(`${ADD_DEVICE_ONBOARDING_STORAGE_KEY_PREFIX}${vaultId}`, "complete");
}

/** Format a nonnegative invitation lifetime as minutes and zero-padded seconds. */
export function formatPairingCountdown(milliseconds: number): string {
  const seconds = Math.max(0, Math.ceil(milliseconds / 1_000));
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}
