import { describe, expect, it } from "vitest";
import type { PairingStatus } from "$lib/api/sync-devices";
import type { Translate } from "$lib/i18n/translator.svelte";
import { LocalizedError } from "$lib/i18n/user-errors";
import {
  deviceJoinStage,
  formatSyncDeviceError,
  formatPairingCodeError,
  hasNewEnrolledDevice,
  invitationBaseline,
} from "./add-device-workflow";

const t = ((key: string, value?: string) => value ? `${key}:${value}` : key) as Translate;

describe("formatSyncDeviceError", () => {
  it("turns transfer blockers into direct recovery guidance", () => {
    expect(formatSyncDeviceError("active Chat work blocks the snapshot copy", t)).toBe(
      "syncDevices.blockerChat",
    );
    expect(formatSyncDeviceError("active Pomodoro run blocks the snapshot copy", t)).toBe(
      "syncDevices.blockerFocus",
    );
    expect(formatSyncDeviceError(
      "Close running Chat terminals before moving or replacing this vault",
      t,
    )).toBe("syncDevices.blockerTerminal");
  });

  it("explains each refused copy of the synced vault before any generic failure", () => {
    expect(formatSyncDeviceError(
      "the vault this snapshot replaces could not be backed up on this device: write backup: no space left",
      t,
    )).toBe("syncDevices.replacedVaultBackupFailed");
    expect(formatSyncDeviceError("the folder chosen for the synced vault is not empty", t)).toBe(
      "syncDevices.joinFolderNotEmpty",
    );
    expect(formatSyncDeviceError(
      new Error("the folder chosen for the synced vault is inside another vault"),
      t,
    )).toBe("syncDevices.joinFolderInsideVault");
  });

  it("turns coordinator failures into same-network retry guidance", () => {
    expect(formatSyncDeviceError(new Error("connect coordinator: refused"), t)).toBe(
      "syncDevices.unreachable",
    );
  });

  it("explains the per-device snapshot limit instead of a connectivity failure", () => {
    const message =
      "this device requested the vault too often; wait before requesting another copy";
    expect(formatSyncDeviceError(message, t)).toBe("syncDevices.bundleRequestLimit");
    expect(formatSyncDeviceError(new Error(message), t)).toBe("syncDevices.bundleRequestLimit");
  });

  it("explains disabled pairing instead of a connectivity or transfer failure", () => {
    const message =
      "device pairing is disabled because its saved state could not be loaded: read pairing state: network transfer is active";
    expect(formatSyncDeviceError(message, t)).toBe("syncDevices.pairingDisabled");
    expect(formatSyncDeviceError(new Error(message), t)).toBe("syncDevices.pairingDisabled");
  });

  it("explains a missing or unreadable sync network key instead of a connectivity failure", () => {
    const missing =
      "this device's sync network key is missing from the system keyring; remove this device from sync if it is enrolled, reset sync, restart Ganbaru, then enroll again";
    expect(formatSyncDeviceError(missing, t)).toBe("syncDevices.deviceKeyMissing");
    const unavailable =
      "this device's sync network key could not be read from the system keyring: secret service connection unavailable";
    expect(formatSyncDeviceError(unavailable, t)).toBe("syncDevices.deviceKeyUnavailable");
    expect(formatSyncDeviceError(new Error(unavailable), t)).toBe(
      "syncDevices.deviceKeyUnavailable",
    );
  });

  it("explains a slow Android background service instead of a busy or unreachable coordinator", () => {
    for (const cause of [
      "invalidate Guardian rules: Distractions guardian is unavailable",
      "Guardian publication is busy; retry this operation",
      "Native Focus platform delivery has not quiesced",
    ]) {
      const message = `Android background service did not pause for the vault change: ${cause}`;
      expect(formatSyncDeviceError(message, t)).toBe("syncDevices.androidServiceSlow");
    }
  });

  it("explains a dropped vault copy as a connectivity failure", () => {
    expect(formatSyncDeviceError("transfer was interrupted", t)).toBe("syncDevices.unreachable");
  });

  it("explains a busy coordinator instead of a connectivity failure", () => {
    const message = "the coordinator is handling too many connections; retry shortly";
    expect(formatSyncDeviceError(message, t)).toBe("syncDevices.coordinatorBusy");
    expect(formatSyncDeviceError(new Error(message), t)).toBe("syncDevices.coordinatorBusy");
  });

  it("turns schema mismatches into update guidance", () => {
    expect(formatSyncDeviceError(
      "sync compatibility mismatch between Ganbaru 1.0 and 2.0",
      t,
    )).toBe("syncDevices.incompatibleVersions");
    expect(formatSyncDeviceError(
      "sync network protocol version 22 is not 23; the other side needs an update",
      t,
    )).toBe("syncDevices.incompatibleVersions");
  });

  it("names the side that needs an update when the versions order", () => {
    expect(formatSyncDeviceError(
      "sync compatibility mismatch between Ganbaru 0.4.2 and 0.5.0: device_needs_update",
      t,
    )).toBe("syncDevices.thisDeviceNeedsUpdate");
    expect(formatSyncDeviceError(
      "sync compatibility mismatch between Ganbaru 0.5.0 and 0.4.2: server_needs_update",
      t,
    )).toBe("syncDevices.otherDeviceNeedsUpdate");
  });

  it("explains that another coordinator must be left first", () => {
    expect(formatSyncDeviceError(
      "this device is already enrolled with another coordinator",
      t,
    )).toBe("syncDevices.differentCoordinator");
  });

  it("explains that device sync pauses while another vault is open", () => {
    expect(formatSyncDeviceError("the synced vault is not active on this device", t))
      .toBe("syncDevices.syncedVaultInactive");
    expect(formatSyncDeviceError("uploaded vault is not active on the coordinator", t))
      .toBe("syncDevices.coordinatorVaultInactive");
    expect(formatSyncDeviceError("requested vault is not active on the coordinator", t))
      .toBe("syncDevices.coordinatorVaultInactive");
  });

  it("explains each way a coordinator can leave an enrollment unapproved", () => {
    expect(formatSyncDeviceError("the coordinator declined this device", t))
      .toBe("syncDevices.enrollmentDeclined");
    expect(formatSyncDeviceError("the coordinator did not approve this device in time", t))
      .toBe("syncDevices.enrollmentUnanswered");
    expect(formatSyncDeviceError("the coordinator did not answer the enrollment", t))
      .toBe("syncDevices.enrollmentUnanswered");
    expect(formatSyncDeviceError("another device is waiting for approval on the coordinator", t))
      .toBe("syncDevices.enrollmentBusy");
    expect(formatSyncDeviceError("this device is no longer waiting for approval", t))
      .toBe("syncDevices.enrollmentGone");
  });

  it("never shows unmatched native text", () => {
    expect(formatSyncDeviceError(new Error("write /home/user/secret: disk quota exceeded"), t))
      .toBe("syncDevices.failed");
  });

  it("keeps localized text the frontend already produced", () => {
    expect(formatSyncDeviceError(new LocalizedError("Localized refusal"), t)).toBe("Localized refusal");
  });
});

describe("formatPairingCodeError", () => {
  it("gives useful feedback for malformed and expired codes", () => {
    expect(formatPairingCodeError(
      "decode pairing invitation: expected value at line 1 column 1", t,
    )).toBe("syncDevices.codeInvalid");
    expect(formatPairingCodeError(
      "pairing invitation has expired", t,
    )).toBe("syncDevices.codeExpired");
  });

  it("preserves guidance for connection failures", () => {
    expect(formatPairingCodeError("connect coordinator: refused", t)).toBe(
      "syncDevices.unreachable",
    );
  });

  it("asks for the new code when the coordinator replaced the one in use", () => {
    expect(formatPairingCodeError("the pairing code on the coordinator was replaced", t))
      .toBe("syncDevices.enrollmentReplaced");
  });
});

describe("hasNewEnrolledDevice", () => {
  it("keeps an invitation open while the existing membership is unchanged", () => {
    expect(hasNewEnrolledDevice(
      new Set(["phone-1"]),
      [{ deviceId: "phone-1" }],
    )).toBe(false);
  });

  it("detects the device enrolled through the active invitation", () => {
    expect(hasNewEnrolledDevice(
      new Set(["phone-1"]),
      [{ deviceId: "phone-1" }, { deviceId: "laptop-2" }],
    )).toBe(true);
  });
});

describe("deviceJoinStage", () => {
  const alone: PairingStatus = {
    deviceId: "desktop-1",
    enrolled: false,
    serverSync: false,
    devices: [],
    peerDeviceId: null,
    peerLabel: null,
    coordinatorEndpoint: null,
    vaultId: "vault-1",
    revokedByCoordinator: false,
    replicaReady: false,
    canInvite: true,
    untouchedStarterVault: false,
    identityLost: false,
    pendingEnrollment: null,
    lastCompletedCopy: null,
  };
  const withPhone: PairingStatus = {
    ...alone,
    enrolled: true,
    replicaReady: true,
    devices: [{ deviceId: "phone-1", label: "Pixel", isCoordinator: false, kind: "phone" }],
  };
  const copied = (transferId: string): PairingStatus =>
    ({ ...withPhone, lastCompletedCopy: { deviceId: "phone-1", transferId } });

  describe("on the inviting computer", () => {
    const stage = (status: PairingStatus, before: PairingStatus | null, approved = true) => deviceJoinStage({
      status,
      invited: before && invitationBaseline(before),
      approved,
      copiesOnEnroll: false,
      copyError: null,
    });

    it("shows nothing until the user approves a device, then connects", () => {
      expect(stage(alone, alone, false)).toBeNull();
      expect(stage(alone, alone)).toEqual({ kind: "connecting" });
    });

    it("waits for an enrolled device until that device opened its copy", () => {
      expect(stage(withPhone, alone)).toEqual({ kind: "waiting" });
      expect(stage(copied("transfer-1"), alone)).toEqual({ kind: "added", deviceId: "phone-1" });
    });

    it("does not take the copy of an earlier join for the new one", () => {
      const before = { ...alone, lastCompletedCopy: { deviceId: "phone-1", transferId: "transfer-1" } };
      expect(stage(copied("transfer-1"), before)).toEqual({ kind: "waiting" });
      expect(stage(copied("transfer-2"), before)).toEqual({ kind: "added", deviceId: "phone-1" });
    });

    it("ignores the copy of a device that is not enrolled", () => {
      const other = { ...withPhone, lastCompletedCopy: { deviceId: "laptop-2", transferId: "transfer-2" } };
      expect(stage(other, alone)).toEqual({ kind: "waiting" });
    });

    it("lets a new code take the screen after a device enrolled, and follows that device again", () => {
      expect(stage(withPhone, withPhone, false)).toBeNull();
      expect(stage(withPhone, withPhone)).toEqual({ kind: "waiting" });
      expect(stage(copied("transfer-1"), withPhone, false)).toEqual({ kind: "added", deviceId: "phone-1" });
    });

    it("picks a join up again after a restart, when it showed no code", () => {
      expect(stage(alone, null, false)).toBeNull();
      expect(stage(withPhone, null, false)).toEqual({ kind: "waiting" });
      expect(stage(copied("transfer-1"), null, false)).toEqual({ kind: "added", deviceId: "phone-1" });
    });
  });

  it("follows the copy on the joining phone and shows its failure", () => {
    const joined = { ...withPhone, coordinatorEndpoint: "192.0.2.1:43822", replicaReady: false };
    const stage = (status: PairingStatus, copyError: string | null) => deviceJoinStage({
      status, invited: null, approved: false, copiesOnEnroll: true, copyError,
    });
    expect(stage(joined, null)).toEqual({ kind: "copying" });
    expect(stage(joined, "unreachable")).toEqual({ kind: "failed", error: "unreachable" });
    expect(stage({ ...joined, replicaReady: true }, null)).toEqual({ kind: "added", deviceId: null });
  });
});
