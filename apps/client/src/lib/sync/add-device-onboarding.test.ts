import { describe, expect, it } from "vitest";
import {
  completeAddDeviceOnboarding,
  formatPairingCountdown,
  addDeviceOnboardingCompleted,
} from "./add-device-onboarding";

describe("add device onboarding state", () => {
  it("persists completion only for the active vault", () => {
    const values = new Map<string, string>();
    const storage = {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => { values.set(key, value); },
    };

    expect(addDeviceOnboardingCompleted(storage, "vault-a")).toBe(false);
    completeAddDeviceOnboarding(storage, "vault-a");
    expect(addDeviceOnboardingCompleted(storage, "vault-a")).toBe(true);
    expect(addDeviceOnboardingCompleted(storage, "vault-b")).toBe(false);
    completeAddDeviceOnboarding(storage, "vault-b");
    expect(addDeviceOnboardingCompleted(storage, "vault-a")).toBe(true);
    expect(addDeviceOnboardingCompleted(storage, "vault-b")).toBe(true);
  });

  it("does not treat onboarding state without a vault as completion", () => {
    const storage = {
      getItem: (key: string) => key === "ganbaru.add-device-onboarding.v1:" ? "complete" : null,
    };

    expect(addDeviceOnboardingCompleted(storage, "vault-a")).toBe(false);
  });

  it("formats invitation expiry without rounding down early", () => {
    expect(formatPairingCountdown(180_000)).toBe("3:00");
    expect(formatPairingCountdown(300_000)).toBe("5:00");
    expect(formatPairingCountdown(299_001)).toBe("5:00");
    expect(formatPairingCountdown(299_000)).toBe("4:59");
    expect(formatPairingCountdown(-1)).toBe("0:00");
  });
});
