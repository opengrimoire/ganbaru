import { describe, expect, it } from "vitest";
import { OFF_SYNC_STATUS, SYNC_ERROR_CODES, SYNC_RELAY_PROBLEMS, type SyncStatusView } from "$lib/api/sync";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import {
  canRequestSync,
  syncClockAheadLines,
  syncConnectionLabel,
  syncDegradedRows,
  syncErrorMessage,
  SYNC_ERROR_MESSAGE_KEYS,
  formatSyncTime,
  syncConflictLines,
  syncDeviceAcknowledgementLines,
  syncDeviceGivenName,
  syncDeviceName,
  syncDeviceVersion,
  syncDeviceUnreachableSince,
  syncCannotReachDevices,
  syncShortTimestamp,
  syncHeldLines,
  syncLastExchangeLabel,
  syncRecoveryTotal,
  syncDeliveryLines,
  syncRelayLines,
  syncRelayProblemLabel,
  syncRoleLabel,
  syncStatusDescription,
  syncStateLabel,
  syncHasVersionProblem,
  syncHeadline,
  isSyncVersionErrorCode,
  syncVersionLines,
  syncWarnings,
  syncUncountedDeviceLines,
} from "./status";
import { SyncPresentationRegistry } from "./presentation-registry";

const t: Translate = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;
const NOW = Date.UTC(2026, 9, 9, 12, 0);

function status(overrides: Partial<SyncStatusView>): SyncStatusView {
  return { ...OFF_SYNC_STATUS, held: { ...OFF_SYNC_STATUS.held }, ...overrides };
}

describe("sync status presentation", () => {
  it("uses relative time within the last hour and absolute time after", () => {
    expect(formatSyncTime(t, "en", NOW - 5 * 60_000, NOW)).toBe("5 min ago");
    expect(formatSyncTime(t, "en", NOW, NOW)).toBe("Now");
    expect(formatSyncTime(t, "en", NOW - 2 * 3_600_000, NOW)).not.toContain("min");
  });

  it("treats exchange times ahead of this clock as now", () => {
    expect(formatSyncTime(t, "en", NOW + 10 * 60_000, NOW)).toBe("Now");
  });

  it("labels a vault that never exchanged", () => {
    expect(syncLastExchangeLabel(t, "en", status({ state: "idle" }), NOW)).toBe("Not synced yet");
    expect(syncLastExchangeLabel(t, "en", status({ state: "idle", lastExchangeAtMs: NOW - 60_000 }), NOW))
      .toBe("Last synced: 1 min ago");
  });

  it("says what a hub does while it has no exchange of its own", () => {
    expect(syncLastExchangeLabel(t, "en", status({ state: "idle", role: "hub" }), NOW))
      .toBe("Your other devices sync through this device");
  });

  it("does not call a device with waiting changes up to date", () => {
    const waiting = status({ state: "idle", pendingLocalChanges: 444, lastExchangeAtMs: NOW });
    expect(syncHeadline(t, waiting)).toBe("444 changes waiting to sync");
    expect(syncStatusDescription(t, "en", waiting, NOW)).toBe("Last synced: Now");
    const offline = { ...waiting, state: "offline" as const };
    expect(syncHeadline(t, offline)).toBe(syncStateLabel(t, "offline"));
    expect(syncStatusDescription(t, "en", offline, NOW)).toBe("444 changes waiting to sync");
    expect(syncStatusDescription(t, "en", status({ state: "idle", lastExchangeAtMs: NOW }), NOW)).toBe("Last synced: Now");
  });

  it("lists only nonzero held reasons with plural wording", () => {
    expect(syncHeldLines(t, status({}))).toEqual([]);
    const lines = syncHeldLines(t, status({ held: { newerFormat: 1, newerManifest: 0, invalid: 2 } }));
    expect(lines).toEqual([
      "1 change needs a newer version of Ganbaru",
      "2 changes were rejected because they were invalid",
    ]);
  });

  it("describes conflicts per table in the words of the owning domain", () => {
    const presentations = new SyncPresentationRegistry().register({
      label: () => "Notes",
      tables: { notes: { conflicts: (_t, count) => `${count} notes in conflict` }, note_tags: {} },
      changed: () => {},
    });
    const conflicts = [
      { table: "notes", count: 2 },
      { table: "note_tags", count: 0 },
      { table: "events", count: 1 },
      { table: "tasks", count: 1 },
    ];
    expect(syncConflictLines(t, presentations, status({ conflicts }))).toEqual([
      { table: "notes", line: "2 notes in conflict" },
      { table: "events", line: t("sync.conflicts", 1) },
      { table: "tasks", line: t("sync.conflicts", 1) },
    ]);
    expect(syncConflictLines(t, presentations, status({}))).toEqual([]);
  });

  it("totals recovery offers across tables", () => {
    expect(syncRecoveryTotal(status({}))).toBe(0);
    expect(syncRecoveryTotal(status({ recovery: [{ table: "quick_notes", count: 2 }, { table: "projects", count: 1 }] })))
      .toBe(3);
  });

  it("allows manual requests only while the service can exchange", () => {
    expect(canRequestSync(status({ state: "idle" }))).toBe(true);
    expect(canRequestSync(status({ state: "offline" }))).toBe(true);
    expect(canRequestSync(status({ state: "error" }))).toBe(true);
    expect(canRequestSync(status({ state: "off" }))).toBe(false);
    expect(canRequestSync(status({ state: "paused", paused: true }))).toBe(false);
    expect(canRequestSync(status({ state: "syncing" }))).toBe(false);
  });

  it("names each device whose clock runs far ahead", () => {
    expect(syncClockAheadLines(t, status({}))).toEqual([]);
    const lines = syncClockAheadLines(t, status({
      clockAheadDevices: [
        { deviceId: "a", deviceLabel: "Laptop", ownDevice: false },
        { deviceId: "b", deviceLabel: null, ownDevice: false },
        { deviceId: "d", deviceLabel: null, ownDevice: false },
        { deviceId: "c", deviceLabel: "Phone", ownDevice: true },
      ],
    }));
    expect(lines).toHaveLength(3);
    expect(lines[0]).toContain("The clock on Laptop is ahead");
    expect(lines[1]).toContain("The clock on another device is ahead");
    expect(lines[2]).toContain("Some edits from this device");
  });

  it("explains each device the coordinator does not count", () => {
    expect(syncUncountedDeviceLines(t, status({}))).toEqual([]);
    const lines = syncUncountedDeviceLines(t, status({
      uncountedDevices: [
        { device: { deviceId: "a", deviceLabel: "Old phone", ownDevice: false }, standing: "dormant" },
        { device: { deviceId: "b", deviceLabel: null, ownDevice: false }, standing: "relinkRequired" },
      ],
    }));
    expect(lines.map((entry) => entry.deviceId)).toEqual(["a", "b"]);
    expect(lines[0].line).toContain("Sync no longer waits for Old phone");
    expect(lines[1].line).toBe("Add another device again so it can sync.");
  });

  it("reports each device's last acknowledgement and the ones with none yet", () => {
    expect(syncDeviceAcknowledgementLines(t, "en", status({}), NOW)).toEqual([]);
    const lines = syncDeviceAcknowledgementLines(t, "en", status({
      deviceAcknowledgements: [
        { device: { deviceId: "a", deviceLabel: "Laptop", ownDevice: false }, lastAcknowledgedAtMs: NOW - 5 * 60_000 },
        { device: { deviceId: "b", deviceLabel: null, ownDevice: false }, lastAcknowledgedAtMs: null },
      ],
    }), NOW);
    expect(lines).toEqual([
      { deviceId: "a", line: "Last confirmation from Laptop: 5 min ago" },
      { deviceId: "b", line: "No confirmation from another device yet" },
    ]);
  });

  it("names own, labeled, and unknown devices", () => {
    expect(syncDeviceName({ deviceId: "a", deviceLabel: "Laptop", ownDevice: true }, "This device", "Another device"))
      .toBe("This device");
    expect(syncDeviceName({ deviceId: "b", deviceLabel: "Phone", ownDevice: false }, "This device", "Another device"))
      .toBe("Phone");
    expect(syncDeviceName({ deviceId: "c", deviceLabel: null, ownDevice: false }, "This device", "Another device"))
      .toBe("Another device");
  });

  it("prefers the name the user gave a device over its enrolled label", () => {
    const names = { b: "Alice's phone", c: "Bob's laptop", a: "Desk" };
    expect(syncDeviceName({ deviceId: "b", deviceLabel: "Phone", ownDevice: false }, "This device", "Another device", names))
      .toBe("Alice's phone");
    expect(syncDeviceName({ deviceId: "c", deviceLabel: null, ownDevice: false }, "This device", "Another device", names))
      .toBe("Bob's laptop");
    expect(syncDeviceName({ deviceId: "a", deviceLabel: "Laptop", ownDevice: true }, "This device", "Another device", names))
      .toBe("This device");
    expect(syncDeviceGivenName({ deviceId: "a", deviceLabel: "Laptop", ownDevice: true }, names)).toBe("Desk");
    expect(syncDeviceGivenName({ deviceId: "d", deviceLabel: "Laptop", ownDevice: false }, names)).toBe("Laptop");
  });

  it("reads the version a device last reported, and this device's own build", () => {
    const view = status({
      builds: {
        thisDevice: { appVersion: "1.4.0", platform: "desktop" },
        devices: [{ device: { deviceId: "b", deviceLabel: "Phone", ownDevice: false }, appVersion: "1.3.2", platform: "android", observedAtMs: 1, reachable: true }],
        relay: null,
      },
    });
    expect(syncDeviceVersion(view, { deviceId: "a", deviceLabel: "Laptop", ownDevice: true })).toBe("1.4.0");
    expect(syncDeviceVersion(view, { deviceId: "b", deviceLabel: "Phone", ownDevice: false })).toBe("1.3.2");
    expect(syncDeviceVersion(view, { deviceId: "c", deviceLabel: null, ownDevice: false })).toBeNull();
  });
});

describe("device reachability", () => {
  const ref = (deviceId: string) => ({ deviceId, deviceLabel: null, ownDevice: false });
  const build = (deviceId: string, reachable: boolean | null, observedAtMs = 1) => ({
    device: ref(deviceId), appVersion: "1.0.0", platform: "android" as const, observedAtMs, reachable,
  });

  it("reports since when a device stopped answering", () => {
    const view = status({ state: "idle", builds: { thisDevice: null, devices: [build("b", false, 900), build("c", true)], relay: null } });
    expect(syncDeviceUnreachableSince(view, ref("b"))).toBe(900);
    expect(syncDeviceUnreachableSince(view, ref("c"))).toBeNull();
    expect(syncDeviceUnreachableSince(view, ref("d"))).toBeNull();
    expect(syncDeviceUnreachableSince(view, { ...ref("b"), ownDevice: true })).toBeNull();
  });

  it("cannot reach devices while offline or when every device heard from stopped answering", () => {
    const builds = (devices: ReturnType<typeof build>[]) => ({ thisDevice: null, devices, relay: null });
    expect(syncCannotReachDevices(status({ state: "offline", builds: builds([]) }))).toBe(true);
    expect(syncCannotReachDevices(status({ state: "idle", builds: builds([build("b", false), build("c", null)]) }))).toBe(true);
    expect(syncCannotReachDevices(status({ state: "idle", builds: builds([build("b", false), build("c", true)]) }))).toBe(false);
    expect(syncCannotReachDevices(status({ state: "idle", builds: builds([build("b", null)]) }))).toBe(false);
    expect(syncCannotReachDevices(status({ state: "idle", paused: true, builds: builds([build("b", false)]) }))).toBe(false);
  });

  it("formats a short timestamp in the given time zone", () => {
    expect(syncShortTimestamp(Date.UTC(2026, 11, 5, 18, 7, 42), "America/Mexico_City")).toBe("2026-12-05 12:07");
  });
});

describe("sync state labels", () => {
  it("labels every state and role", () => {
    expect(syncStateLabel(t, "waiting_for_identity")).toBe("Waiting for your other device to confirm this one");
    expect(syncStateLabel(t, "idle")).toBe("Up to date");
    expect(syncRoleLabel(t, "hub")).toBe("Your other devices sync through this device");
  });
});

describe("sync connectivity", () => {
  const lan = { network: "lan", address: "192.168.1.20:43821" } as const;

  it("labels the connection of a client only while it is enrolled", () => {
    expect(syncConnectionLabel(t, status({ state: "idle", role: "client", connection: lan })))
      .toBe("Connected over local network at 192.168.1.20:43821");
    expect(syncConnectionLabel(t, status({
      state: "syncing",
      role: "client",
      connection: { network: "overlay", address: "100.64.0.7:43821" },
    }))).toBe("Connected over overlay network at 100.64.0.7:43821");
    expect(syncConnectionLabel(t, status({ state: "offline", role: "client", connection: lan }))).toBeNull();
    expect(syncConnectionLabel(t, status({ state: "error", role: "client", connection: lan }))).toBeNull();
    expect(syncConnectionLabel(t, status({ state: "idle", role: "hub", connection: lan }))).toBeNull();
    expect(syncConnectionLabel(t, status({ state: "idle", role: "client" }))).toBeNull();
  });

  it("explains each degraded reason with its recovery action", () => {
    const rows = syncDegradedRows(t, status({
      state: "offline",
      role: "client",
      degraded: ["backgroundRestricted", "standbyRestricted", "localNetworkDenied", "firewallAuthorizationRequired"],
    }));
    expect(rows.map((row) => [row.reason, row.action])).toEqual([
      ["backgroundRestricted", "openBatterySettings"],
      ["standbyRestricted", "openBatterySettings"],
      ["localNetworkDenied", null],
      ["firewallAuthorizationRequired", null],
    ]);
    expect(rows[3]?.label).toContain("Your main device was not found");
    expect(rows.every((row) => !row.label.startsWith("sync."))).toBe(true);
  });

  it("leaves desktop firewall access to the local network access setting", () => {
    expect(syncDegradedRows(t, status({ state: "idle", role: "hub", degraded: ["firewallAuthorizationRequired"] }))).toEqual([]);
    const rows = syncDegradedRows(t, status({
      state: "idle",
      role: "client",
      degraded: ["firewallAuthorizationRequired", "firewallPeerListenerBlocked"],
    }));
    expect(rows.map((row) => [row.reason, row.action])).toEqual([["firewallAuthorizationRequired", null]]);
  });
});

describe("relay delivery counts", () => {
  const relay = {
    lastPassAtMs: NOW - 2 * 60_000,
    lastContactAtMs: null,
    sent: 0,
    received: 0,
    undelivered: 0,
    uploadedFiles: 0,
    downloadedFiles: 0,
    deferredFiles: 0,
    storedBytes: 0,
    quotaBytes: 0,
    problem: null,
  };

  it("shows nothing for a vault without a relay pass", () => {
    expect(syncRelayLines(t, "en", status({ state: "idle" }), NOW)).toEqual([]);
  });

  it("shows only the pass time after a settled pass", () => {
    expect(syncRelayLines(t, "en", status({ state: "idle", relay }), NOW)).toEqual(["Server checked 2 min ago"]);
  });

  it("lists each nonzero count with plural wording", () => {
    const lines = syncRelayLines(t, "en", status({
      state: "idle",
      relay: { ...relay, sent: 1, received: 3, undelivered: 2, uploadedFiles: 1, downloadedFiles: 2, deferredFiles: 1 },
    }), NOW);
    expect(lines).toEqual([
      "Server checked 2 min ago",
      "1 change sent through the server",
      "3 changes received through the server",
      "1 file uploaded to the server",
      "2 files downloaded from the server",
      "1 large file waits for a network without data limits",
    ]);
  });

  it("shows storage only when the relay reports a quota, then the localized problem and last contact", () => {
    const lines = syncRelayLines(t, "en", status({
      state: "error",
      relay: {
        ...relay,
        storedBytes: 1_500_000,
        quotaBytes: 100_000_000,
        problem: "busy",
        lastContactAtMs: NOW - 5 * 60_000,
      },
    }), NOW);
    expect(lines.slice(1)).toEqual([
      "Server storage: 1.5 MB of 100 MB",
      "Server: The server is busy. Sync tries again later.",
      "Server last answered 5 min ago",
    ]);
    expect(syncRelayLines(t, "en", status({ state: "idle", relay: { ...relay, storedBytes: 9 } }), NOW)).toHaveLength(1);
  });

  it("says when the relay has not answered at all", () => {
    const lines = syncRelayLines(t, "en", status({ state: "error", relay: { ...relay, problem: "unreachable" } }), NOW);
    expect(lines.slice(1)).toEqual([
      t("sync.relay.problem", syncRelayProblemLabel(t, "unreachable")),
      "The server has not answered since the app started",
    ]);
  });

  it("localizes every relay problem code", () => {
    for (const problem of SYNC_RELAY_PROBLEMS) {
      const label = syncRelayProblemLabel(t, problem);
      expect(label).not.toContain("sync.server.problems");
      expect(label.length).toBeGreaterThan(0);
    }
  });
});

describe("relay delivery stages", () => {
  const relay = {
    lastPassAtMs: NOW,
    lastContactAtMs: NOW,
    sent: 0,
    received: 0,
    undelivered: 0,
    uploadedFiles: 0,
    downloadedFiles: 0,
    deferredFiles: 0,
    storedBytes: 0,
    quotaBytes: 0,
    problem: null,
  };

  it("shows nothing without a relay pass", () => {
    expect(syncDeliveryLines(t, status({ state: "idle", unconfirmed: 3 }))).toEqual([]);
  });

  it("splits unconfirmed changes into saved here and received by the relay", () => {
    expect(syncDeliveryLines(t, status({ state: "idle", unconfirmed: 5, relay: { ...relay, undelivered: 2 } }))).toEqual([
      "2 changes are saved on this device and not on the server yet",
      "3 changes were received by the server and wait for the main device to confirm them",
    ]);
    expect(syncDeliveryLines(t, status({ state: "idle", unconfirmed: 1, relay }))).toEqual([
      "1 change was received by the server and waits for the main device to confirm it",
    ]);
  });

  it("never reports a negative relay count when undelivered changes are not counted as unconfirmed yet", () => {
    expect(syncDeliveryLines(t, status({ state: "idle", unconfirmed: 0, relay: { ...relay, undelivered: 1 } }))).toEqual([
      "1 change is saved on this device and not on the server yet",
    ]);
  });

  it("never credits the relay after a pass that ended before it reported what it holds", () => {
    const failed = { ...relay, undelivered: null, problem: "unreachable" as const };
    expect(syncDeliveryLines(t, status({ state: "error", unconfirmed: 3, relay: failed }))).toEqual([
      "3 changes are saved on this device and not on the server yet",
    ]);
    expect(syncDeliveryLines(t, status({ state: "error", unconfirmed: 0, pendingLocalChanges: 1, relay: failed }))).toEqual([]);
  });

  it("reports everything confirmed only when nothing waits locally or at the anchor", () => {
    expect(syncDeliveryLines(t, status({ state: "idle", relay }))).toEqual(["Every change from this device is confirmed"]);
    expect(syncDeliveryLines(t, status({ state: "idle", pendingLocalChanges: 1, relay }))).toEqual([]);
  });
});

function catalogText(catalog: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (branch, part) =>
      typeof branch === "object" && branch !== null ? (branch as Record<string, unknown>)[part] : undefined,
    catalog,
  );
}

describe("sync error messages", () => {
  it("has an English and a Spanish sentence for every error code", () => {
    for (const code of SYNC_ERROR_CODES) {
      const key = SYNC_ERROR_MESSAGE_KEYS[code];
      expect(typeof catalogText(en, key), `en ${key}`).toBe("string");
      expect(typeof catalogText(es, key), `es ${key}`).toBe("string");
      expect(syncErrorMessage(t, code)).toBe(catalogText(en, key));
    }
  });

  it("explains a failure without a code without showing native text", () => {
    expect(syncErrorMessage(t, null)).toBe("Sync stopped because of an error.");
  });
});

describe("sync version problems", () => {
  const desk = { deviceId: "d", deviceLabel: "Desk", ownDevice: false } as const;
  const phone = { deviceId: "p", deviceLabel: "Phone", ownDevice: false } as const;

  it("lists warnings with a short title and a detail that carries the counts", () => {
    const view = status({
      held: { newerFormat: 0, newerManifest: 44, invalid: 1 },
      versions: { thisDevice: ["anchorServer", "heldOperations"], olderDevices: [desk], serverNeedsUpdate: false, relayNeedsUpdate: true },
    });
    expect(syncWarnings(t, view).map(({ title, detail }) => [title, detail])).toEqual([
      ["Update needed", "Your server runs a newer version"],
      ["Update needed", "44 changes come from a newer data layout"],
      ["Update needed on Desk", "It runs an older version than this device"],
      ["Server update needed", "It runs an older version than this device"],
      ["Rejected changes", "1 change was rejected because it was invalid"],
    ]);
    expect(syncWarnings(t, status({}))).toEqual([]);
  });

  it("names this device first when it runs the older version", () => {
    const view = status({
      state: "offline",
      versions: { thisDevice: ["anchorServer"], olderDevices: [desk], serverNeedsUpdate: false, relayNeedsUpdate: false },
    });
    expect(syncHasVersionProblem(view)).toBe(true);
    expect(syncHeadline(t, view)).toBe("This device needs an update");
    expect(syncVersionLines(t, view).map((line) => line.text)).toEqual([
      "This device needs an update to sync with your server.",
      "Desk needs an update to sync with this device.",
    ]);
    expect(syncVersionLines(t, view).map((line) => line.server)).toEqual([null, null]);
  });

  it("names one older device, or several at once, instead of a bare offline", () => {
    const one = status({
      state: "offline",
      versions: { thisDevice: [], olderDevices: [desk], serverNeedsUpdate: false, relayNeedsUpdate: false },
    });
    expect(syncHeadline(t, one)).toBe("Desk needs an update");
    const both = status({
      state: "error",
      versions: { thisDevice: [], olderDevices: [desk, phone], serverNeedsUpdate: false, relayNeedsUpdate: false },
    });
    expect(syncHeadline(t, both)).toBe("Some of your devices need an update");
  });

  it("names an older server or relay", () => {
    const server = status({
      state: "offline",
      versions: { thisDevice: [], olderDevices: [], serverNeedsUpdate: true, relayNeedsUpdate: true },
    });
    expect(syncHeadline(t, server)).toBe("Your server needs an update");
    expect(syncVersionLines(t, server)).toEqual([
      { text: "Your server needs an update to sync with this device.", server: "anchor" },
      { text: "Your server needs an update to sync with this device.", server: "relay" },
    ]);
  });

  it("keeps the state label while sync still exchanges, and leaves held changes to the held lines", () => {
    const view = status({
      state: "idle",
      versions: { thisDevice: ["heldOperations"], olderDevices: [], serverNeedsUpdate: false, relayNeedsUpdate: false },
    });
    expect(syncHeadline(t, view)).toBe("Up to date");
    expect(syncVersionLines(t, view)).toEqual([]);
    expect(syncHasVersionProblem(view)).toBe(true);
    expect(syncHasVersionProblem(status({ state: "offline" }))).toBe(false);
    expect(syncHeadline(t, status({ state: "offline" }))).toBe(syncStateLabel(t, "offline"));
  });

  it("recognizes the error codes the version lines already explain", () => {
    expect(isSyncVersionErrorCode("serverNeedsUpdate")).toBe(true);
    expect(isSyncVersionErrorCode("deviceNeedsUpdate")).toBe(true);
    expect(isSyncVersionErrorCode("writerLimit")).toBe(false);
    expect(isSyncVersionErrorCode(null)).toBe(false);
  });

  it("words every newer source in both catalogs", () => {
    const spanish: Translate = ((key, ...args) => translateFromPartialCatalog(es, key, ...args)) as Translate;
    for (const source of ["enrolledDevice", "anchorServer", "relay", "mailboxMessages"] as const) {
      const view = status({
        versions: { thisDevice: [source], olderDevices: [], serverNeedsUpdate: false, relayNeedsUpdate: false },
      });
      const [{ text: english }] = syncVersionLines(t, view);
      const [{ text: translated }] = syncVersionLines(spanish, view);
      expect(english).toMatch(/^This device needs an update/);
      expect(translated).toMatch(/^Este dispositivo necesita una actualización/);
    }
  });
});
