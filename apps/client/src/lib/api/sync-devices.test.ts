import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
});

describe("enrolled device status cache", () => {
  it("exposes the last status validated by the native boundary", async () => {
    invokeMock.mockResolvedValue({
      deviceId: "desktop-1",
      enrolled: true,
      serverSync: false,
      devices: [{
        deviceId: "phone-1",
        label: "Phone",
        isCoordinator: false,
        kind: "phone",
      }],
      peerDeviceId: "phone-1",
      peerLabel: "Phone",
      coordinatorEndpoint: null,
      vaultId: "vault-1",
      revokedByCoordinator: false,
      replicaReady: true,
      canInvite: true,
      untouchedStarterVault: false,
      identityLost: true,
    });
    const { getCachedPairingStatus, readPairingStatus } = await import("./sync-devices");

    expect(getCachedPairingStatus()).toBeUndefined();
    const status = await readPairingStatus();

    expect(getCachedPairingStatus()).toBe(status);
    expect(status.devices).toHaveLength(1);
    expect(status.identityLost).toBe(true);
  });

  it("refuses a status that does not state whether the starter vault is untouched", async () => {
    invokeMock.mockResolvedValue({
      deviceId: "phone-1",
      enrolled: false,
      serverSync: false,
      devices: [],
      peerDeviceId: null,
      peerLabel: null,
      coordinatorEndpoint: null,
      vaultId: "vault-1",
      revokedByCoordinator: false,
      replicaReady: false,
      canInvite: false,
    });
    const { getCachedPairingStatus, readPairingStatus } = await import("./sync-devices");

    await expect(readPairingStatus()).rejects.toThrow("Invalid pairing status response");
    expect(getCachedPairingStatus()).toBeUndefined();
  });
});

describe("pending enrollment status", () => {
  const coordinatorStatus = {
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
  };

  it("reports the waiting device with the code it shows", async () => {
    invokeMock.mockResolvedValue({
      ...coordinatorStatus,
      pendingEnrollment: {
        requestId: "enrollment-1",
        deviceLabel: "Pixel",
        deviceKind: "phone",
        code: "ABCD-EFGH-JKMN",
      },
    });
    const { readPairingStatus } = await import("./sync-devices");

    const status = await readPairingStatus();

    expect(status.pendingEnrollment).toEqual({
      requestId: "enrollment-1",
      deviceLabel: "Pixel",
      deviceKind: "phone",
      code: "ABCD-EFGH-JKMN",
    });
  });

  it("distinguishes no waiting device from a platform that cannot host enrollment", async () => {
    invokeMock.mockResolvedValueOnce({ ...coordinatorStatus, pendingEnrollment: null });
    invokeMock.mockResolvedValueOnce(coordinatorStatus);
    const { readPairingStatus } = await import("./sync-devices");

    expect((await readPairingStatus()).pendingEnrollment).toBeNull();
    expect((await readPairingStatus()).pendingEnrollment).toBeUndefined();
  });

  it("reports the latest copy a device opened and refuses one that names no transfer", async () => {
    const copy = { deviceId: "phone-1", transferId: "transfer-1" };
    invokeMock.mockResolvedValueOnce({ ...coordinatorStatus, lastCompletedCopy: copy });
    invokeMock.mockResolvedValueOnce({ ...coordinatorStatus, lastCompletedCopy: null });
    invokeMock.mockResolvedValueOnce({ ...coordinatorStatus, lastCompletedCopy: { deviceId: "phone-1" } });
    const { readPairingStatus } = await import("./sync-devices");

    expect((await readPairingStatus()).lastCompletedCopy).toEqual(copy);
    expect((await readPairingStatus()).lastCompletedCopy).toBeNull();
    await expect(readPairingStatus()).rejects.toThrow("Invalid completed copy response");
  });

  it("refuses a waiting device without a code", async () => {
    invokeMock.mockResolvedValue({
      ...coordinatorStatus,
      pendingEnrollment: {
        requestId: "enrollment-1",
        deviceLabel: "Pixel",
        deviceKind: "phone",
      },
    });
    const { getCachedPairingStatus, readPairingStatus } = await import("./sync-devices");

    await expect(readPairingStatus()).rejects.toThrow("Invalid pending enrollment response");
    expect(getCachedPairingStatus()).toBeUndefined();
  });
});

describe("desktop network access", () => {
  it("reports a network that still needs the user's confirmation", async () => {
    invokeMock.mockResolvedValue({ state: "networkConfirmationRequired" });
    const { grantDesktopNetworkAccess } = await import("./sync-devices");

    await expect(grantDesktopNetworkAccess()).resolves.toEqual({
      state: "networkConfirmationRequired",
    });
    expect(invokeMock).toHaveBeenCalledWith("sync_grant_network_access");
  });

  it("refuses an unknown access state", async () => {
    invokeMock.mockResolvedValue({ state: "allowedEverywhere" });
    const { grantDesktopNetworkAccess } = await import("./sync-devices");

    await expect(grantDesktopNetworkAccess()).rejects.toThrow(
      "Invalid desktop network access response",
    );
  });
});

describe("sync device status", () => {
  it("reports an enrolled device that still needs its first copy", async () => {
    invokeMock.mockResolvedValue({ enrolled: true, coordinatorDeviceId: "desktop-1", bootstrap: "required" });
    const { syncDeviceStatus } = await import("./sync-devices");

    await expect(syncDeviceStatus()).resolves.toEqual({
      enrolled: true,
      coordinatorDeviceId: "desktop-1",
      bootstrap: "required",
    });
    expect(invokeMock).toHaveBeenCalledWith("sync_device_status");
  });

  it("reports an unenrolled device without a coordinator", async () => {
    invokeMock.mockResolvedValue({ enrolled: false, coordinatorDeviceId: null, bootstrap: "none" });
    const { syncDeviceStatus } = await import("./sync-devices");

    await expect(syncDeviceStatus()).resolves.toEqual({
      enrolled: false,
      coordinatorDeviceId: null,
      bootstrap: "none",
    });
  });

  it("refuses an unknown bootstrap state", async () => {
    invokeMock.mockResolvedValue({ enrolled: true, coordinatorDeviceId: "desktop-1", bootstrap: "owner" });
    const { syncDeviceStatus } = await import("./sync-devices");

    await expect(syncDeviceStatus()).rejects.toThrow("Invalid sync device status response");
  });

  it("refuses an enrolled status without a coordinator", async () => {
    invokeMock.mockResolvedValue({ enrolled: true, coordinatorDeviceId: null, bootstrap: "none" });
    const { syncDeviceStatus } = await import("./sync-devices");

    await expect(syncDeviceStatus()).rejects.toThrow("Invalid sync device status response");
  });

  it("refuses a coordinator on an unenrolled status", async () => {
    invokeMock.mockResolvedValue({ enrolled: false, coordinatorDeviceId: "desktop-1", bootstrap: "none" });
    const { syncDeviceStatus } = await import("./sync-devices");

    await expect(syncDeviceStatus()).rejects.toThrow("Invalid sync device status response");
  });
});

describe("vault bootstrap", () => {
  it("copies the synced vault and reports the activated copy", async () => {
    invokeMock.mockResolvedValue({ transferId: "transfer-1", activated: true, inProgress: false });
    const { requestVaultBootstrap } = await import("./sync-devices");

    await expect(requestVaultBootstrap()).resolves.toEqual({
      transferId: "transfer-1",
      activated: true,
      inProgress: false,
    });
    expect(invokeMock).toHaveBeenCalledWith("sync_request_snapshot");
  });

  it("refuses an outcome without the in-progress flag", async () => {
    invokeMock.mockResolvedValue({ transferId: null, activated: false });
    const { requestVaultBootstrap } = await import("./sync-devices");

    await expect(requestVaultBootstrap()).rejects.toThrow("Invalid vault bootstrap response");
  });
});

describe("local copy recovery", () => {
  it("keeps this device's copy without a response value", async () => {
    invokeMock.mockResolvedValue(null);
    const { recoverLocalVaultCopy } = await import("./sync-devices");

    await expect(recoverLocalVaultCopy()).resolves.toBeUndefined();
    expect(invokeMock).toHaveBeenCalledWith("sync_recover_local_copy");
  });
});

describe("server setup QR", () => {
  it("passes the frame to the native decoder and answers the pasteable code", async () => {
    invokeMock.mockResolvedValue("ganbaru-anchor:abc");
    const { decodeServerSetupQr } = await import("./sync-devices");

    await expect(decodeServerSetupQr(2, 1, new Uint8Array([0, 255]))).resolves.toBe("ganbaru-anchor:abc");
    expect(invokeMock).toHaveBeenCalledWith("sync_decode_server_qr", { width: 2, height: 1, luma: [0, 255] });
  });

  it("refuses an answer that is not a server setup code", async () => {
    const { decodeServerSetupQr } = await import("./sync-devices");
    for (const answer of [null, 7, "ganbaru-relay:abc"]) {
      invokeMock.mockResolvedValueOnce(answer);
      await expect(decodeServerSetupQr(1, 1, new Uint8Array([0]))).rejects.toThrow("Invalid server setup QR response");
    }
  });
});
