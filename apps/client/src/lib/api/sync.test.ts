import { describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  addSyncServer,
  confirmSyncRecoveryKitSaved,
  createSyncRecoveryKit,
  discardSyncLateChange,
  forceSyncAnchor,
  getSyncAuthority,
  getSyncContests,
  getSyncRecoveryKitState,
  getSyncCompanionHost,
  getSyncServerStatus,
  listenSyncApplied,
  listenSyncCollaboration,
  listenSyncStatus,
  listSyncLateChanges,
  listSyncOutbox,
  listSyncRecovery,
  mapSyncAuthority,
  mapSyncContests,
  mapSyncForceAnchorOutcome,
  mapSyncLateChange,
  mapSyncLateChanges,
  mapSyncNotice,
  mapSyncOutboxEntry,
  mapSyncPendingRecoveryKit,
  mapSyncRecoveryKitState,
  mapSyncCompanionError,
  mapSyncServerError,
  mapSyncServerRemoval,
  mapSyncServerView,
  mapSyncStatus,
  objectSyncContest,
  NO_SYNC_PEER_BUILDS,
  OFF_SYNC_STATUS,
  regenerateSyncRecoveryKit,
  removeSyncDevice,
  removeSyncServer,
  restoreSyncLateChange,
  restoreSyncRecovery,
  rotateSyncRecoveryKit,
  resumeSyncRecords,
  saveSyncRecoveryKitFile,
  takeSyncAnchor,
  turnOffSyncCompanion,
  turnOnSyncCompanion,
  yieldSyncContest,
} from "./sync";

const channels = vi.hoisted(() => [] as { onmessage: (value: unknown) => void }[]);

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  Channel: class {
    onmessage: (value: unknown) => void = () => {};
    constructor() {
      channels.push(this);
    }
  },
}));

function validStatus(): Record<string, unknown> {
  return {
    state: "idle",
    role: "client",
    paused: false,
    lastExchangeAtMs: 1_000,
    lastError: null,
    lastErrorCode: null,
    pendingLocalChanges: 2,
    waiting: 0,
    held: { newerFormat: 0, newerManifest: 1, invalid: 0 },
    conflicts: [{ table: "quick_notes", count: 3 }],
    recovery: [{ table: "quick_notes", count: 1 }],
    clockAheadDevices: [{ deviceId: "device-b", deviceLabel: "Laptop", ownDevice: false }],
    uncountedDevices: [{ device: { deviceId: "device-c", deviceLabel: "Old phone", ownDevice: false }, standing: "dormant" }],
    deviceAcknowledgements: [{ device: { deviceId: "device-c", deviceLabel: "Old phone", ownDevice: false }, lastAcknowledgedAtMs: 600 }],
    connection: { network: "lan", address: "192.168.1.20:43821" },
    degraded: ["localNetworkDenied"],
    unconfirmed: 3,
    oldestUnconfirmedAtMs: 500,
    displacedVersions: 4,
    anchorUnreachableSinceMs: 700,
    relay: validRelay(),
    versions: validVersions(),
    builds: validBuilds(),
  };
}

function validVersions(): Record<string, unknown> {
  return {
    thisDevice: ["enrolledDevice", "heldOperations"],
    olderDevices: [{ deviceId: "device-d", deviceLabel: "Desk", ownDevice: false }],
    serverNeedsUpdate: true,
    relayNeedsUpdate: false,
  };
}

function validBuilds(): Record<string, unknown> {
  return {
    thisDevice: { appVersion: "1.3.0", platform: "desktop" },
    devices: [{ device: { deviceId: "device-e", deviceLabel: "Phone", ownDevice: false }, appVersion: "1.2.0", platform: "android", observedAtMs: 800, reachable: false }],
    relay: { version: "1.2.5", observedAtMs: 850 },
  };
}

function validRelay(): Record<string, unknown> {
  return {
    lastPassAtMs: 900,
    sent: 4,
    received: 2,
    undelivered: 1,
    uploadedFiles: 1,
    downloadedFiles: 0,
    deferredFiles: 2,
    storedBytes: 4_096,
    quotaBytes: 1_048_576,
    lastContactAtMs: 880,
    problem: null,
  };
}

describe("sync API boundary", () => {
  it("maps a native status", () => {
    expect(mapSyncStatus(validStatus())).toEqual({
      state: "idle",
      role: "client",
      paused: false,
      lastExchangeAtMs: 1_000,
      lastError: null,
      lastErrorCode: null,
      pendingLocalChanges: 2,
      waiting: 0,
      held: { newerFormat: 0, newerManifest: 1, invalid: 0 },
      conflicts: [{ table: "quick_notes", count: 3 }],
      recovery: [{ table: "quick_notes", count: 1 }],
      clockAheadDevices: [{ deviceId: "device-b", deviceLabel: "Laptop", ownDevice: false }],
      uncountedDevices: [{ device: { deviceId: "device-c", deviceLabel: "Old phone", ownDevice: false }, standing: "dormant" }],
      deviceAcknowledgements: [{ device: { deviceId: "device-c", deviceLabel: "Old phone", ownDevice: false }, lastAcknowledgedAtMs: 600 }],
      connection: { network: "lan", address: "192.168.1.20:43821" },
      degraded: ["localNetworkDenied"],
      unconfirmed: 3,
      oldestUnconfirmedAtMs: 500,
      displacedVersions: 4,
      anchorUnreachableSinceMs: 700,
      relay: validRelay(),
      versions: validVersions(),
      builds: validBuilds(),
    });
  });

  it("refuses relay delivery counts that are not counts", () => {
    expect(() => mapSyncStatus({ ...validStatus(), relay: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), sent: -1 } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), quotaBytes: 1.5 } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), problem: 3 } })).toThrow();
    expect(() =>
      mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), problem: "the relay is down" } }),
    ).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), lastContactAtMs: -5 } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), relay: { ...validRelay(), lastContactAtMs: undefined } })).toThrow();
    expect(mapSyncStatus({ ...validStatus(), relay: null }).relay).toBeNull();
  });

  it("maps relay problems and a relay that has not answered yet", () => {
    const relay = mapSyncStatus({
      ...validStatus(),
      relay: { ...validRelay(), lastContactAtMs: null, problem: "setupCodeRefused" },
    }).relay;
    expect(relay?.problem).toBe("setupCodeRefused");
    expect(relay?.lastContactAtMs).toBeNull();
  });

  it("maps server status, removal, and typed server errors", async () => {
    const server = {
      mode: "relay",
      endpoints: ["relay.example.net:7443"],
      certificateFingerprint: "ab".repeat(32),
      canManage: true,
      probe: { protocolVersion: 1, compatible: true, problem: null },
      companion: null,
    };
    vi.mocked(invoke).mockResolvedValueOnce(server);
    await expect(getSyncServerStatus()).resolves.toEqual(server);
    expect(invoke).toHaveBeenLastCalledWith("sync_server_status", undefined);
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(getSyncServerStatus()).resolves.toBeNull();
    expect(() => mapSyncServerView({ ...server, mode: "mirror" })).toThrow();
    expect(() => mapSyncServerView({ ...server, probe: { ...server.probe, problem: "down" } })).toThrow();
    expect(() => mapSyncServerView({ ...server, endpoints: [7443] })).toThrow();
    expect(mapSyncServerView({ ...server, mode: "anchor", probe: null }).probe).toBeNull();

    vi.mocked(invoke).mockResolvedValueOnce({ relayCleared: false, problem: "unreachable" });
    await expect(removeSyncServer()).resolves.toEqual({ relayCleared: false, problem: "unreachable" });
    expect(() => mapSyncServerRemoval({ relayCleared: "yes", problem: null })).toThrow();

    vi.mocked(invoke).mockResolvedValueOnce("proposed");
    await expect(addSyncServer("ganbaru-relay:CODE", false)).resolves.toBe("proposed");
    expect(invoke).toHaveBeenLastCalledWith("sync_add_server", {
      code: "ganbaru-relay:CODE",
      takeAnchor: false,
    });
    vi.mocked(invoke).mockRejectedValueOnce({ code: "relay", problem: "alreadyClaimed" });
    await expect(addSyncServer("ganbaru-relay:CODE", false)).rejects.toMatchObject({
      code: "relay",
      problem: "alreadyClaimed",
    });
    vi.mocked(invoke).mockResolvedValueOnce("waitingForAnchor");
    await expect(addSyncServer("ganbaru-anchor:CODE", true)).resolves.toBe("waitingForAnchor");
    vi.mocked(invoke).mockResolvedValueOnce("teleported");
    await expect(addSyncServer("ganbaru-anchor:CODE", true)).rejects.toThrow();
    vi.mocked(invoke).mockRejectedValueOnce({ code: "serverNeedsUpdate" });
    await expect(addSyncServer("ganbaru-anchor:CODE", true)).rejects.toMatchObject({
      code: "serverNeedsUpdate",
      problem: null,
    });
    expect(mapSyncServerError("socket closed").code).toBe("failed");
    expect(mapSyncServerError({ code: "relay", problem: "melted" }).code).toBe("failed");
    expect(mapSyncServerError({ code: "teapot" }).code).toBe("failed");
  });

  it("maps the delivery of a full copy to other people", async () => {
    const probe = { protocolVersion: null, compatible: false, problem: "unreachable" };
    const companion = { endpoints: ["home.example.net:43824"], probe, reason: "portTaken" };
    const server = {
      mode: "anchor",
      endpoints: ["home.example.net:43823"],
      certificateFingerprint: "ab".repeat(32),
      canManage: true,
      probe: null,
      companion,
    };
    expect(mapSyncServerView(server)).toEqual(server);
    expect(() => mapSyncServerView({ ...server, companion: { ...companion, reason: "bored" } })).toThrow();
    expect(() => mapSyncServerView({ ...server, companion: { ...companion, probe: null } })).toThrow();

    vi.mocked(invoke).mockResolvedValueOnce("home.example.net");
    await expect(getSyncCompanionHost()).resolves.toBe("home.example.net");
    vi.mocked(invoke).mockResolvedValueOnce({ step: "done", addressAnswered: false });
    await expect(turnOnSyncCompanion("home.example.net")).resolves.toEqual({ step: "done", addressAnswered: false });
    expect(invoke).toHaveBeenLastCalledWith("sync_turn_on_companion", { address: "home.example.net" });
    vi.mocked(invoke).mockResolvedValueOnce("waitingForAnchor");
    await expect(turnOffSyncCompanion()).resolves.toBe("waitingForAnchor");

    vi.mocked(invoke).mockRejectedValueOnce({ code: "refused", reason: "noSpace" });
    await expect(turnOnSyncCompanion("home.example.net")).rejects.toMatchObject({ problem: "noSpace" });
    expect(mapSyncCompanionError({ code: "addressClosed" }).problem).toBe("addressClosed");
    expect(mapSyncCompanionError({ code: "refused", reason: "bored" }).problem).toBe("failed");
    expect(mapSyncCompanionError("socket closed").problem).toBe("failed");
  });

  it("maps the off status of a vault that does not sync", () => {
    expect(mapSyncStatus({ ...OFF_SYNC_STATUS, held: { ...OFF_SYNC_STATUS.held } })).toEqual(OFF_SYNC_STATUS);
  });

  it("refuses version problems that are missing or name an unknown source", () => {
    expect(() => mapSyncStatus({ ...validStatus(), versions: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), versions: { ...validVersions(), thisDevice: ["calendar"] } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), versions: { ...validVersions(), olderDevices: [{}] } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), versions: { ...validVersions(), serverNeedsUpdate: "yes" } })).toThrow();
  });

  it("maps devices with no reported build and refuses malformed builds", () => {
    expect(mapSyncStatus({ ...validStatus(), builds: { thisDevice: null, devices: [], relay: null } }).builds).toEqual(NO_SYNC_PEER_BUILDS);
    expect(() => mapSyncStatus({ ...validStatus(), builds: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), builds: { ...validBuilds(), thisDevice: { appVersion: "1.3.0", platform: "watch" } } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), builds: { ...validBuilds(), devices: [{ appVersion: "1.0.0", platform: "desktop", observedAtMs: 1 }] } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), builds: { ...validBuilds(), relay: { version: "1.0.0", observedAtMs: -1 } } })).toThrow();
  });

  it("maps a known error code", () => {
    expect(mapSyncStatus({ ...validStatus(), lastErrorCode: "writerLimit" }).lastErrorCode).toBe("writerLimit");
    expect(mapSyncStatus({ ...validStatus(), lastErrorCode: "bootstrapRequired" }).lastErrorCode).toBe("bootstrapRequired");
    expect(mapSyncStatus({ ...validStatus(), state: "offline", lastErrorCode: "coordinatorRemoved" }).lastErrorCode)
      .toBe("coordinatorRemoved");
  });

  it("accepts the device needs update error code", () => {
    expect(mapSyncStatus({ ...validStatus(), state: "error", lastErrorCode: "deviceNeedsUpdate" }).lastErrorCode)
      .toBe("deviceNeedsUpdate");
  });

  it("accepts the fork claim unproven error code", () => {
    expect(mapSyncStatus({ ...validStatus(), state: "error", lastErrorCode: "forkClaimUnproven" }).lastErrorCode)
      .toBe("forkClaimUnproven");
  });

  it("maps an unknown relay delivery count and rejects a malformed one", () => {
    const withUndelivered = (undelivered: unknown) => ({ ...validStatus(), relay: { ...validRelay(), undelivered } });
    expect(mapSyncStatus(withUndelivered(null)).relay?.undelivered).toBeNull();
    expect(() => mapSyncStatus(withUndelivered(-1))).toThrow();
    expect(() => mapSyncStatus(withUndelivered(undefined))).toThrow();
  });

  it("maps a device that acknowledged nothing and rejects malformed acknowledgements", () => {
    const device = { deviceId: "device-c", deviceLabel: null, ownDevice: false };
    const withAcknowledgements = (deviceAcknowledgements: unknown) => ({ ...validStatus(), deviceAcknowledgements });
    expect(mapSyncStatus(withAcknowledgements([{ device, lastAcknowledgedAtMs: null }])).deviceAcknowledgements)
      .toEqual([{ device, lastAcknowledgedAtMs: null }]);
    expect(() => mapSyncStatus(withAcknowledgements([{ device, lastAcknowledgedAtMs: -1 }]))).toThrow();
    expect(() => mapSyncStatus(withAcknowledgements([{ device }]))).toThrow();
    expect(() => mapSyncStatus(withAcknowledgements([{ lastAcknowledgedAtMs: 1 }]))).toThrow();
    expect(() => mapSyncStatus(withAcknowledgements(undefined))).toThrow();
  });

  it("maps every device standing and rejects malformed uncounted devices", () => {
    const device = { deviceId: "device-c", deviceLabel: null, ownDevice: false };
    const status = mapSyncStatus({
      ...validStatus(),
      uncountedDevices: [{ device, standing: "dormant" }, { device, standing: "relinkRequired" }],
    });
    expect(status.uncountedDevices.map((entry) => entry.standing)).toEqual(["dormant", "relinkRequired"]);
    expect(() => mapSyncStatus({ ...validStatus(), uncountedDevices: [{ device, standing: "counted" }] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), uncountedDevices: [{ standing: "dormant" }] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), uncountedDevices: undefined })).toThrow();
  });

  it("maps an overlay connection and every degraded reason", () => {
    const status = mapSyncStatus({
      ...validStatus(),
      connection: { network: "overlay", address: "[fd7a:115c:a1e0::1]:43821" },
      degraded: ["backgroundRestricted", "standbyRestricted", "localNetworkDenied", "firewallAuthorizationRequired"],
    });
    expect(status.connection).toEqual({ network: "overlay", address: "[fd7a:115c:a1e0::1]:43821" });
    expect(status.degraded).toEqual([
      "backgroundRestricted",
      "standbyRestricted",
      "localNetworkDenied",
      "firewallAuthorizationRequired",
    ]);
  });

  it("rejects malformed connections and degraded reasons", () => {
    expect(() => mapSyncStatus({ ...validStatus(), connection: { network: "wan", address: "1.2.3.4:1" } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), connection: { network: "lan" } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), connection: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), degraded: ["batteryLow"] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), degraded: ["localNetworkDenied", "localNetworkDenied"] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), degraded: undefined })).toThrow();
  });

  it("rejects unknown states, roles, and negative counts", () => {
    expect(() => mapSyncStatus({ ...validStatus(), state: "enrolled" })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), role: "relay" })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), waiting: -1 })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), lastErrorCode: "diskFull" })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), clockAheadDevices: [{ deviceId: "device-b" }] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), held: { newerFormat: 0, newerManifest: 0 } })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), recovery: [{ table: "quick_notes", count: -1 }] })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), recovery: 1 })).toThrow();
  });

  it("maps status and applied notices and rejects malformed ones", () => {
    expect(mapSyncNotice({ kind: "applied", tables: ["quick_notes", "quick_note_tags"] })).toEqual({
      kind: "applied",
      tables: ["quick_notes", "quick_note_tags"],
    });
    expect(mapSyncNotice({ kind: "status", status: validStatus() })).toEqual({ kind: "status", status: mapSyncStatus(validStatus()) });
    expect(() => mapSyncNotice({ kind: "applied", tables: [1] })).toThrow();
    expect(() => mapSyncNotice({ kind: "status", status: { ...validStatus(), state: "enrolled" } })).toThrow();
    expect(mapSyncNotice({ kind: "collaboration" })).toEqual({ kind: "collaboration" });
    expect(() => mapSyncNotice({ kind: "moved", tables: [] })).toThrow();
    expect(() => mapSyncNotice(["quick_notes"])).toThrow();
  });

  it("shares one subscription, routes notices by kind, and unsubscribes after the last listener", async () => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue(undefined);
    channels.length = 0;
    const statuses: unknown[] = [];
    const applied: string[][] = [];
    const stopStatus = await listenSyncStatus((status) => statuses.push(status));
    const stopApplied = await listenSyncApplied((tables) => applied.push(tables));

    expect(channels).toHaveLength(1);
    const subscribe = vi.mocked(invoke).mock.calls.filter(([command]) => command === "sync_subscribe");
    expect(subscribe).toHaveLength(1);
    const { subscriptionId } = subscribe[0]?.[1] as { subscriptionId: string };

    channels[0]?.onmessage({ kind: "applied", tables: ["quick_notes"] });
    channels[0]?.onmessage({ kind: "status", status: validStatus() });
    channels[0]?.onmessage({ kind: "applied", tables: "quick_notes" });
    expect(applied).toEqual([["quick_notes"]]);
    expect(statuses).toEqual([mapSyncStatus(validStatus())]);

    stopStatus();
    expect(invoke).not.toHaveBeenCalledWith("sync_unsubscribe", expect.anything());
    stopApplied();
    stopApplied();
    await Promise.resolve();
    await Promise.resolve();
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === "sync_unsubscribe")).toEqual([
      ["sync_unsubscribe", { subscriptionId }],
    ]);
  });

  it("hears collaboration notices and replicated collaboration or contact tables only", async () => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockResolvedValue(undefined);
    channels.length = 0;
    const onChange = vi.fn();
    const stop = await listenSyncCollaboration(onChange);

    channels[0]?.onmessage({ kind: "applied", tables: ["quick_notes", "chat_channels"] });
    channels[0]?.onmessage({ kind: "status", status: validStatus() });
    expect(onChange).not.toHaveBeenCalled();
    channels[0]?.onmessage({ kind: "collaboration" });
    channels[0]?.onmessage({ kind: "applied", tables: ["notes", "collaboration_records"] });
    channels[0]?.onmessage({ kind: "applied", tables: ["contacts"] });
    expect(onChange).toHaveBeenCalledTimes(3);

    stop();
  });

  it("drops a listener whose subscription fails so the next one retries", async () => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockRejectedValueOnce(new Error("closed")).mockResolvedValue(undefined);
    await expect(listenSyncApplied(() => {})).rejects.toThrow("closed");
    const stop = await listenSyncApplied(() => {});
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === "sync_subscribe")).toHaveLength(2);
    stop();
  });

  it("maps recovery offers with their device", async () => {
    vi.mocked(invoke).mockResolvedValueOnce([
      {
        table: "quick_notes",
        rowKey: "note-1",
        title: "Plan",
        preview: "Start",
        descendants: 2,
        unseen: [{ title: "", preview: "Written offline" }],
        unseenOmitted: 3,
        device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
        editedAtMs: 2_000,
      },
    ]);
    await expect(listSyncRecovery()).resolves.toEqual([
      {
        table: "quick_notes",
        rowKey: "note-1",
        title: "Plan",
        preview: "Start",
        descendants: 2,
        unseen: [{ title: "", preview: "Written offline" }],
        unseenOmitted: 3,
        device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
        editedAtMs: 2_000,
      },
    ]);
  });

  it("rejects recovery offers without a valid descendant count", async () => {
    const offer = {
      table: "quick_notes",
      rowKey: "note-1",
      title: "Plan",
      preview: "Start",
      unseen: [],
      unseenOmitted: 0,
      device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
      editedAtMs: 2_000,
    };
    vi.mocked(invoke).mockResolvedValueOnce([offer]);
    await expect(listSyncRecovery()).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce([{ ...offer, descendants: -1 }]);
    await expect(listSyncRecovery()).rejects.toThrow();
  });

  it("rejects recovery offers without valid unseen texts", async () => {
    const offer = {
      table: "projects",
      rowKey: "project-1",
      title: "Launch",
      preview: "",
      descendants: 1,
      unseenOmitted: 0,
      device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
      editedAtMs: 2_000,
    };
    vi.mocked(invoke).mockResolvedValueOnce([offer]);
    await expect(listSyncRecovery()).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce([{ ...offer, unseen: [{ title: "" }] }]);
    await expect(listSyncRecovery()).rejects.toThrow();
  });

  it("rejects recovery offers without a valid omitted unseen count", async () => {
    const offer = {
      table: "projects",
      rowKey: "project-1",
      title: "Launch",
      preview: "",
      descendants: 1,
      unseen: [],
      device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
      editedAtMs: 2_000,
    };
    vi.mocked(invoke).mockResolvedValueOnce([offer]);
    await expect(listSyncRecovery()).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce([{ ...offer, unseenOmitted: 1.5 }]);
    await expect(listSyncRecovery()).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce([{ ...offer, unseenOmitted: 2 }]);
    await expect(listSyncRecovery()).resolves.toMatchObject([{ unseenOmitted: 2 }]);
  });

  it("sends the recovery target and returns the restored id", async () => {
    vi.mocked(invoke).mockResolvedValueOnce("note-9");
    await expect(restoreSyncRecovery({ table: "quick_notes", rowKey: "note-1" })).resolves.toBe("note-9");
    expect(invoke).toHaveBeenLastCalledWith("sync_recovery_restore", { target: { table: "quick_notes", rowKey: "note-1" } });
  });

  it("rejects malformed unconfirmed counts", () => {
    expect(() => mapSyncStatus({ ...validStatus(), unconfirmed: -1 })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), unconfirmed: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), oldestUnconfirmedAtMs: "yesterday" })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), displacedVersions: undefined })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), anchorUnreachableSinceMs: -1 })).toThrow();
    expect(() => mapSyncStatus({ ...validStatus(), anchorUnreachableSinceMs: undefined })).toThrow();
  });
});

function validDevice(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    device: { deviceId: "device-a", deviceLabel: "Desk", ownDevice: true },
    kind: "desktop",
    role: "admin",
    enrolledRevision: 1,
    removedRevision: null,
    quarantined: false,
    anchor: true,
    ...overrides,
  };
}

function validAuthority(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    anchorDeviceId: "device-a",
    epoch: 1,
    revision: 4,
    frozen: false,
    ownIsAdmin: true,
    devices: [
      validDevice(),
      validDevice({
        device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
        kind: "mobile",
        role: "member",
        enrolledRevision: 2,
        removedRevision: 4,
        quarantined: true,
        anchor: false,
      }),
    ],
    ...overrides,
  };
}

function validLateChange(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    removalRevision: 4,
    device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
    table: "quick_notes",
    rowKey: "note-1",
    kind: "values",
    title: "Plan",
    preview: "Start",
    changedAtMs: 3_000,
    restorable: true,
    decisionPending: false,
    ...overrides,
  };
}

describe("sync authority API boundary", () => {
  it("maps the authority state with every device field", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(validAuthority());
    const authority = await getSyncAuthority();
    expect(authority?.devices[1]).toEqual({
      device: { deviceId: "device-b", deviceLabel: null, ownDevice: false },
      kind: "mobile",
      role: "member",
      enrolledRevision: 2,
      removedRevision: 4,
      quarantined: true,
      anchor: false,
    });
    expect(authority?.ownIsAdmin).toBe(true);
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(getSyncAuthority()).resolves.toBeNull();
  });

  it("rejects malformed authority states", () => {
    expect(() => mapSyncAuthority(validAuthority({ frozen: "no" }))).toThrow();
    expect(() => mapSyncAuthority(validAuthority({ devices: [validDevice({ role: "owner" })] }))).toThrow();
    expect(() => mapSyncAuthority(validAuthority({ devices: [validDevice({ kind: "tablet" })] }))).toThrow();
    expect(() => mapSyncAuthority(validAuthority({ devices: [validDevice({ removedRevision: -1 })] }))).toThrow();
    expect(() => mapSyncAuthority(validAuthority({ devices: [validDevice(), validDevice()] }))).toThrow();
    expect(() =>
      mapSyncAuthority(validAuthority({
        devices: [validDevice(), validDevice({ device: { deviceId: "device-c", deviceLabel: null, ownDevice: false } })],
      })),
    ).toThrow();
  });

  it("maps outbox entries and ties the rejection reason to the rejected state", async () => {
    const target = { deviceId: "device-b", deviceLabel: "Phone", ownDevice: false };
    vi.mocked(invoke).mockResolvedValueOnce([
      { change: "remove", target, createdAtMs: 9, state: "rejected", rejection: "last_admin" },
      { change: "replaceRecoveryKit", target: null, createdAtMs: 8, state: "pending", rejection: null },
      { change: "handover", target: null, createdAtMs: 7, state: "held", rejection: null },
      { change: "serverConfig", target: null, createdAtMs: 6, state: "pending", rejection: null },
    ]);
    const entries = await listSyncOutbox();
    expect(entries.map((entry) => [entry.change, entry.state, entry.rejection])).toEqual([
      ["remove", "rejected", "last_admin"],
      ["replaceRecoveryKit", "pending", null],
      ["handover", "held", null],
      ["serverConfig", "pending", null],
    ]);
    expect(entries[0]?.target).toEqual(target);
    expect(mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "lapsed", rejection: null }, "entry").state).toBe("lapsed");
    expect(mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "awaitingUpdate", rejection: null }, "entry").state).toBe("awaitingUpdate");
    expect(() => mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "lapsed", rejection: "not_admin" }, "entry")).toThrow();
    expect(() => mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "rejected", rejection: null }, "entry")).toThrow();
    expect(() => mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "pending", rejection: "not_admin" }, "entry")).toThrow();
    expect(() => mapSyncOutboxEntry({ change: "remove", target: null, createdAtMs: 1, state: "rejected", rejection: "bad_luck" }, "entry")).toThrow();
    expect(() => mapSyncOutboxEntry({ change: "rename", target: null, createdAtMs: 1, state: "pending", rejection: null }, "entry")).toThrow();
  });

  it("maps late changes, including a deletion without a time", async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      changes: [validLateChange(), validLateChange({ kind: "tombstone", changedAtMs: null, restorable: false, decisionPending: true })],
      total: 5,
    });
    const { changes, total } = await listSyncLateChanges();
    expect(total).toBe(5);
    expect(changes[0]).toEqual({ ...validLateChange() });
    expect(changes[1]).toMatchObject({ kind: "tombstone", changedAtMs: null, restorable: false, decisionPending: true });
    expect(() => mapSyncLateChanges({ changes: [validLateChange()], total: 0 })).toThrow();
    expect(() => mapSyncLateChanges({ changes: [validLateChange()] })).toThrow();
    expect(() => mapSyncLateChanges([validLateChange()])).toThrow();
    expect(() => mapSyncLateChange(validLateChange({ kind: "moved" }), "late")).toThrow();
    expect(() => mapSyncLateChange(validLateChange({ removalRevision: undefined }), "late")).toThrow();
    expect(() => mapSyncLateChange(validLateChange({ decisionPending: 1 }), "late")).toThrow();
    expect(() => mapSyncLateChange(validLateChange({ restorable: "yes" }), "late")).toThrow();
    expect(() => mapSyncLateChange(validLateChange({ restorable: undefined }), "late")).toThrow();
  });

  it("maps the recovery kit state and refuses an empty code or a malformed QR matrix", async () => {
    const qr = { width: 2, modules: [true, false, false, true] };
    const kit = { code: "ABCD-EFGH", qr, active: true };
    vi.mocked(invoke).mockResolvedValueOnce({ stored: true, pending: kit });
    await expect(getSyncRecoveryKitState()).resolves.toEqual({ stored: true, pending: kit });
    expect(invoke).toHaveBeenLastCalledWith("sync_recovery_kit_state");
    vi.mocked(invoke).mockResolvedValueOnce({ stored: false, pending: null });
    await expect(getSyncRecoveryKitState()).resolves.toEqual({ stored: false, pending: null });
    expect(() => mapSyncPendingRecoveryKit({ ...kit, code: " " }, "kit")).toThrow();
    expect(() => mapSyncPendingRecoveryKit({ ...kit, qr: { width: 2, modules: [true] } }, "kit")).toThrow();
    expect(() => mapSyncPendingRecoveryKit({ ...kit, qr: undefined }, "kit")).toThrow();
    expect(() => mapSyncRecoveryKitState({ stored: "yes", pending: null })).toThrow();
    expect(() => mapSyncRecoveryKitState({ stored: true })).toThrow();
  });

  it("creates, replaces, and confirms the recovery kit with their native names", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(createSyncRecoveryKit()).resolves.toBeUndefined();
    expect(invoke).toHaveBeenLastCalledWith("sync_create_recovery_kit");
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(regenerateSyncRecoveryKit()).resolves.toBeUndefined();
    expect(invoke).toHaveBeenLastCalledWith("sync_regenerate_recovery_kit");
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(rotateSyncRecoveryKit("ABCD-WXYZ")).resolves.toBeUndefined();
    expect(invoke).toHaveBeenLastCalledWith("sync_rotate_recovery_kit", { kitCode: "ABCD-WXYZ" });
    vi.mocked(invoke).mockResolvedValueOnce(false);
    await expect(confirmSyncRecoveryKitSaved("WXYZ")).resolves.toBe(false);
    expect(invoke).toHaveBeenLastCalledWith("sync_recovery_kit_saved", { lastGroup: "WXYZ" });
    vi.mocked(invoke).mockResolvedValueOnce(true);
    await expect(confirmSyncRecoveryKitSaved("WXYZ")).resolves.toBe(true);
    vi.mocked(invoke).mockResolvedValueOnce("true");
    await expect(confirmSyncRecoveryKitSaved("WXYZ")).rejects.toThrow();
  });

  it("sends late change targets, device ids, and kit text with their native names", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    const target = { removalRevision: 4, table: "quick_notes", rowKey: "note-1" };
    await restoreSyncLateChange(target);
    expect(invoke).toHaveBeenLastCalledWith("sync_late_change_restore", { target });
    await discardSyncLateChange(target);
    expect(invoke).toHaveBeenLastCalledWith("sync_late_change_discard", { target });
    await removeSyncDevice("device-b");
    expect(invoke).toHaveBeenLastCalledWith("sync_remove_device", { deviceId: "device-b" });
    vi.mocked(invoke).mockResolvedValueOnce(true);
    await expect(saveSyncRecoveryKitFile("kit.txt", "code")).resolves.toBe(true);
    expect(invoke).toHaveBeenLastCalledWith("vault_pick_and_write_recovery_kit", { defaultName: "kit.txt", contents: "code" });
    vi.mocked(invoke).mockResolvedValueOnce("yes");
    await expect(saveSyncRecoveryKitFile("kit.txt", "code")).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce(-1);
    await expect(takeSyncAnchor()).rejects.toThrow();
  });
});

const HASH_A = "a".repeat(64);
const HASH_B = "b".repeat(64);
const HASH_C = "c".repeat(64);
const HASH_D = "d".repeat(64);

function ref(deviceId: string, ownDevice = false): Record<string, unknown> {
  return { deviceId, deviceLabel: null, ownDevice };
}

function validCandidate(hash: string, target: string, overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    hash,
    parent: { hash: HASH_A, revision: 7 },
    kind: "forced",
    target: ref(target),
    signer: ref(target),
    targetEnrolledRevision: 2,
    targetEnroller: ref("anchor"),
    withdrawnInFavorOf: null,
    local: false,
    ...overrides,
  };
}

function validContest(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    rootHash: HASH_A,
    epoch: 3,
    anchor: ref("anchor"),
    frozenAt: { hash: HASH_A, revision: 7 },
    cause: "contested",
    candidates: [
      validCandidate(HASH_B, "laptop", { local: true, target: ref("own", true) }),
      validCandidate(HASH_C, "intruder", { withdrawnInFavorOf: HASH_B, signer: null, targetEnroller: null }),
    ],
    objections: [{ hash: HASH_D, against: HASH_C, objector: ref("anchor"), withdrawn: false }],
    yields: [{ hash: HASH_D, author: null, to: HASH_B }],
    held: [ref("intruder")],
    localRole: { kind: "contestant", candidate: HASH_B },
    actions: [
      { kind: "yieldTo", candidate: HASH_C },
      { kind: "useKit", points: [{ entry: { hash: HASH_A, revision: 7 }, epoch: 3, place: { kind: "head" } }] },
    ],
    ...overrides,
  };
}

function validContests(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    contests: [validContest()],
    losingRemovals: [{ device: ref("phone"), removedBy: ref("intruder"), revision: 8 }],
    storage: {
      backstop: "reserve",
      alerts: [
        { kind: "device", device: ref("intruder"), bytes: 4_000_000 },
        { kind: "total", bytes: 9_000_000 },
        { kind: "forkedWriter", writer: "e".repeat(32), device: null },
      ],
    },
    ...overrides,
  };
}

describe("sync contest API boundary", () => {
  it("maps contests, losing removals, and storage alerts", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(validContests());
    const contests = await getSyncContests();
    expect(invoke).toHaveBeenLastCalledWith("sync_contests");
    expect(contests?.contests[0]?.candidates[1]).toEqual({
      hash: HASH_C,
      parent: { hash: HASH_A, revision: 7 },
      kind: "forced",
      target: { deviceId: "intruder", deviceLabel: null, ownDevice: false },
      signer: null,
      targetEnrolledRevision: 2,
      targetEnroller: null,
      withdrawnInFavorOf: HASH_B,
      local: false,
    });
    expect(contests?.contests[0]?.localRole).toEqual({ kind: "contestant", candidate: HASH_B });
    expect(contests?.losingRemovals[0]?.removedBy?.deviceId).toBe("intruder");
    expect(contests?.storage.backstop).toBe("reserve");
    expect(contests?.storage.alerts.map((alert) => alert.kind)).toEqual(["device", "total", "forkedWriter"]);
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await expect(getSyncContests()).resolves.toBeNull();
  });

  it("maps a lone take without a freeze point", () => {
    const taken = validContest({ cause: "taken", frozenAt: null, localRole: { kind: "anchor" }, actions: [] });
    expect(mapSyncContests(validContests({ contests: [taken] })).contests[0]?.frozenAt).toBeNull();
  });

  it("rejects contests that break their invariants", () => {
    const rejects = (contest: Record<string, unknown>) =>
      expect(() => mapSyncContests(validContests({ contests: [contest] }))).toThrow();
    rejects(validContest({ cause: "taken" }));
    rejects(validContest({ frozenAt: null }));
    rejects(validContest({ candidates: [validCandidate(HASH_B, "a"), validCandidate(HASH_B, "b")] }));
    rejects(validContest({ actions: [{ kind: "object", candidate: HASH_D }] }));
    rejects(validContest({ actions: [{ kind: "useKit", points: [] }] }));
    rejects(validContest({ rootHash: HASH_A.toUpperCase() }));
    rejects(validContest({ rootHash: "a".repeat(63) }));
    rejects(validContest({ cause: "unknown" }));
    rejects(validContest({ candidates: [validCandidate(HASH_B, "a", { kind: "admin" })] }));
    rejects(validContest({ localRole: { kind: "contestant" } }));
    expect(() => mapSyncContests(validContests({ storage: { backstop: "full", alerts: [] } }))).toThrow();
    expect(() =>
      mapSyncContests(validContests({ storage: { backstop: null, alerts: [{ kind: "forkedWriter", writer: "e", device: null }] } })),
    ).toThrow();
    expect(() =>
      mapSyncContests(validContests({ storage: { backstop: null, alerts: [{ kind: "total", bytes: -1 }] } })),
    ).toThrow();
  });

  it("sends contest choices, the resume, and the kit review with their native names", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(12);
    await expect(yieldSyncContest(HASH_B)).resolves.toBe(12);
    expect(invoke).toHaveBeenLastCalledWith("sync_contest_yield", { handover: HASH_B });
    vi.mocked(invoke).mockResolvedValueOnce(13);
    await expect(objectSyncContest(HASH_C)).resolves.toBe(13);
    expect(invoke).toHaveBeenLastCalledWith("sync_contest_object", { handover: HASH_C });
    vi.mocked(invoke).mockResolvedValueOnce(-1);
    await expect(objectSyncContest(HASH_C)).rejects.toThrow();
    vi.mocked(invoke).mockResolvedValueOnce(undefined);
    await resumeSyncRecords();
    expect(invoke).toHaveBeenLastCalledWith("sync_records_resume");
    vi.mocked(invoke).mockResolvedValueOnce({ revision: 14, incomplete: 0 });
    const point = { hash: HASH_A, revision: 7 };
    await expect(
      forceSyncAnchor({ kitCode: "CODE", point, removeDevices: ["intruder"], quarantineAnchor: false }),
    ).resolves.toEqual({ revision: 14, incomplete: 0 });
    expect(invoke).toHaveBeenLastCalledWith("sync_force_anchor", {
      kitCode: "CODE",
      point,
      removeDevices: ["intruder"],
      quarantineAnchor: false,
    });
  });

  it("force anchor reads the outcome", () => {
    expect(mapSyncForceAnchorOutcome({ revision: 21, incomplete: 2 })).toEqual({ revision: 21, incomplete: 2 });
    for (const invalid of [
      14,
      null,
      { revision: 21 },
      { revision: 21, incomplete: -1 },
      { revision: 21, incomplete: 1.5 },
      { revision: "21", incomplete: 0 },
      { revision: Number.MAX_SAFE_INTEGER + 1, incomplete: 0 },
    ]) {
      expect(() => mapSyncForceAnchorOutcome(invalid)).toThrow();
    }
  });
});
