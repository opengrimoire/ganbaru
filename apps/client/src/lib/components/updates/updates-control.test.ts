import { describe, expect, it } from "vitest";
import type { ProviderInstanceRead, ProviderUpdateRead } from "$lib/chat/contracts";
import {
  appUpdatePending,
  cliUpdateName,
  cliUpdateEntries,
  offersUpdateAll,
  runCliUpdateSteps,
  runnableCliUpdates,
  syncGapStartsUpdateCheck,
  syncUpdateNeed,
  newerPeerBuild,
  otherDeviceUpdates,
  STALE_BUILD_AFTER_MS,
} from "./updates-control";
import { NO_SYNC_PEER_BUILDS, NO_SYNC_VERSION_PROBLEMS, type SyncBuildPlatform, type SyncDeviceBuild, type SyncPeerBuilds } from "$lib/api/sync";
import type { UpdateStatus } from "$lib/stores/updates.svelte";

const NOW_MS = Date.parse("2026-11-17T12:00:00Z");

function provider(instanceId: string, familyId: string, lastUsedAt: string | null = null): ProviderInstanceRead {
  return {
    configuration: {
      schemaVersion: 1,
      instanceId,
      familyId,
      label: instanceId,
      enabled: true,
      executable: familyId,
      providerHome: null,
      launchArguments: [],
      environment: {},
      credentialReferences: {},
      providerConfig: { schemaVersion: 1, value: {} },
    },
    runtimeReview: [],
    lastProbe: {
      instanceId,
      state: "healthy",
      version: null,
      negotiatedProtocolVersion: null,
      accountLabel: null,
      authSource: null,
      accountPlan: null,
      capabilities: { entries: [] },
      authoritySupport: {
        isolatedConversation: true,
        internalHostTools: true,
        denyShell: true,
        readOnlyRoot: true,
        writableRoot: true,
        confinedCommands: true,
        networkBoundary: true,
        classifiedPublish: true,
        personApprovedCommands: false,
      },
      checkedAt: "2026-11-17T11:00:00Z",
      detail: null,
      versionAdmission: null,
      agentMinimumVersion: null,
    },
    lastSuccessfulProbeAt: "2026-11-17T11:00:00Z",
    modelCatalog: null,
    usageLimits: null,
    lastUsedAt,
    duplicateOf: null,
  };
}

function update(instanceId: string): ProviderUpdateRead {
  return { instanceId, currentVersion: "1.0.0", latestVersion: "1.1.0", updateCommand: "cli update", runsInApp: true, changelogUrl: null };
}

describe("updates control", () => {
  it("keeps the app update listed from discovery until the restart", () => {
    const pending: UpdateStatus[] = ["available", "downloading", "installed"];
    const settled: UpdateStatus[] = ["idle", "checking", "current", "error"];
    expect(pending.every(appUpdatePending)).toBe(true);
    expect(settled.some(appUpdatePending)).toBe(false);
  });

  it("lists CLI updates in model picker order and drops removed configurations", () => {
    const providers = [
      provider("claude-main", "claude"),
      provider("codex-main", "codex", "2026-11-17T10:00:00Z"),
      provider("cursor-main", "cursor"),
    ];
    const entries = cliUpdateEntries([update("claude-main"), update("removed"), update("codex-main")], providers, NOW_MS);
    expect(entries.map((entry) => entry.provider.configuration.instanceId)).toEqual(["codex-main", "claude-main"]);
  });

  it("lists nothing when no configured provider has an update", () => {
    expect(cliUpdateEntries([], [provider("claude-main", "claude")], NOW_MS)).toEqual([]);
  });

  it("runs every in-app CLI update in panel order and leaves managed installs out", () => {
    const providers = [provider("claude-main", "claude"), provider("codex-main", "codex", "2026-11-17T10:00:00Z")];
    const managed = { ...update("claude-main"), runsInApp: false };
    const entries = cliUpdateEntries([managed, update("codex-main")], providers, NOW_MS);
    expect(runnableCliUpdates(entries)).toEqual(["codex-main"]);
  });

  it("offers updating everything only once two updates can run from the panel", () => {
    expect(offersUpdateAll(false, 1)).toBe(false);
    expect(offersUpdateAll(true, 0)).toBe(false);
    expect(offersUpdateAll(true, 1)).toBe(true);
    expect(offersUpdateAll(false, 2)).toBe(true);
  });
});

describe("runCliUpdateSteps", () => {
  it("finishes the update when only the probe after it fails", async () => {
    const outcome = await runCliUpdateSteps(
      async () => ({ successful: true, output: null }),
      async () => { throw new Error("probe timed out"); },
    );
    expect(outcome.phase).toBe("updated-unprobed");
  });

  it("finishes the update when the probe succeeds", async () => {
    const outcome = await runCliUpdateSteps(async () => ({ successful: true, output: null }), async () => {});
    expect(outcome).toEqual({ phase: "updated" });
  });

  it("reports the command output when the update fails, without probing", async () => {
    let probed = false;
    const outcome = await runCliUpdateSteps(
      async () => ({ successful: false, output: "permission denied" }),
      async () => { probed = true; },
    );
    expect(outcome).toEqual({ phase: "update-failed", output: "permission denied" });
    expect(probed).toBe(false);
  });

  it("reports an update failure without output when the command cannot start", async () => {
    const outcome = await runCliUpdateSteps(async () => { throw new Error("not found"); }, async () => {});
    expect(outcome).toEqual({ phase: "update-failed", output: null });
  });
});

describe("sync version gaps in the updates panel", () => {
  const desk = { deviceId: "d", deviceLabel: "Desk", ownDevice: false } as const;

  it("asks this device to update before naming any other side", () => {
    expect(syncUpdateNeed(NO_SYNC_VERSION_PROBLEMS)).toBe("none");
    expect(syncUpdateNeed({ ...NO_SYNC_VERSION_PROBLEMS, thisDevice: ["relay"], olderDevices: [desk] })).toBe("this-device");
    expect(syncUpdateNeed({ ...NO_SYNC_VERSION_PROBLEMS, olderDevices: [desk] })).toBe("elsewhere");
    expect(syncUpdateNeed({ ...NO_SYNC_VERSION_PROBLEMS, serverNeedsUpdate: true })).toBe("elsewhere");
    expect(syncUpdateNeed({ ...NO_SYNC_VERSION_PROBLEMS, relayNeedsUpdate: true })).toBe("elsewhere");
    expect(syncUpdateNeed(NO_SYNC_VERSION_PROBLEMS, true)).toBe("this-device");
    expect(syncUpdateNeed({ ...NO_SYNC_VERSION_PROBLEMS, olderDevices: [desk] }, true)).toBe("this-device");
  });

  it("starts one update check when this device starts needing an update", () => {
    expect(syncGapStartsUpdateCheck("none", "this-device", "idle")).toBe(true);
    expect(syncGapStartsUpdateCheck("elsewhere", "this-device", "current")).toBe(true);
    expect(syncGapStartsUpdateCheck("none", "this-device", "error")).toBe(true);
    expect(syncGapStartsUpdateCheck("this-device", "this-device", "idle")).toBe(false);
    expect(syncGapStartsUpdateCheck("none", "elsewhere", "idle")).toBe(false);
  });

  it("leaves a check, download, or found release alone", () => {
    const busy: UpdateStatus[] = ["checking", "available", "downloading", "installed"];
    for (const status of busy) expect(syncGapStartsUpdateCheck("none", "this-device", status)).toBe(false);
  });
});

describe("other devices in the updates panel", () => {
  const SEEN_MS = NOW_MS - 60_000;

  function build(deviceId: string, appVersion: string, platform: SyncBuildPlatform = "desktop", observedAtMs = SEEN_MS): SyncDeviceBuild {
    return { device: { deviceId, deviceLabel: deviceId, ownDevice: false }, appVersion, platform, observedAtMs };
  }

  function builds(devices: SyncDeviceBuild[], relay: SyncPeerBuilds["relay"] = null): SyncPeerBuilds {
    return { ...NO_SYNC_PEER_BUILDS, thisDevice: { appVersion: "1.3.0", platform: "desktop" }, devices, relay };
  }

  function lines(peers: SyncPeerBuilds, ownVersion: string | null, latest: string | null = null, versions = NO_SYNC_VERSION_PROBLEMS) {
    return otherDeviceUpdates(peers, versions, ownVersion, latest, NOW_MS).map(
      (entry) => `${entry.key} ${entry.currentVersion}>${entry.targetVersion}${entry.stale ? " stale" : ""}`,
    );
  }

  it("lists own devices, servers, and the relay that run an older build than the newest known version", () => {
    const peers = builds(
      [build("phone", "1.2.0", "android"), build("anchor", "1.1.0", "server"), build("desk", "1.3.0"), build("laptop", "1.4.0")],
      { version: "1.2.5", observedAtMs: SEEN_MS },
    );
    expect(lines(peers, "1.3.0")).toEqual(["device:phone 1.2.0>1.3.0", "device:anchor 1.1.0>1.3.0", "relay 1.2.5>1.3.0"]);
    expect(lines(peers, "1.3.0", "1.3.1")).toEqual([
      "device:phone 1.2.0>1.3.1",
      "device:anchor 1.1.0>1.3.1",
      "device:desk 1.3.0>1.3.1",
      "relay 1.2.5>1.3.1",
    ]);
    expect(otherDeviceUpdates(peers, NO_SYNC_VERSION_PROBLEMS, "1.3.0", null, NOW_MS).map((entry) => entry.server))
      .toEqual([null, "anchor", "relay"]);
    expect(otherDeviceUpdates(peers, NO_SYNC_VERSION_PROBLEMS, "1.3.0", "1.3.1", NOW_MS).map((entry) => entry.kind))
      .toEqual(["phone", "server", "desktop", "relay"]);
  });

  it("orders prereleases below their release and by identifier", () => {
    const peers = builds([build("a", "1.3.0-beta.2"), build("b", "1.3.0-beta.11"), build("c", "1.3.0-alpha")]);
    expect(lines(peers, "1.3.0-beta.11")).toEqual(["device:a 1.3.0-beta.2>1.3.0-beta.11", "device:c 1.3.0-alpha>1.3.0-beta.11"]);
    expect(lines(peers, "1.3.0")).toEqual(["device:a 1.3.0-beta.2>1.3.0", "device:b 1.3.0-beta.11>1.3.0", "device:c 1.3.0-alpha>1.3.0"]);
  });

  it("measures a device on a stable release against stable versions only", () => {
    const peers = builds([build("phone", "1.2.0", "android")]);
    expect(lines(peers, "1.3.0-beta.1")).toEqual([]);
    expect(lines(peers, "1.3.0-beta.1", "1.2.1")).toEqual(["device:phone 1.2.0>1.2.1"]);
  });

  it("leaves out unknown versions, unknown platforms, and an unknown own version", () => {
    const peers = builds([build("odd", "nightly"), build("future", "1.0.0", "other"), build("phone", "1.0.0", "android")]);
    expect(lines(peers, "1.3.0")).toEqual(["device:phone 1.0.0>1.3.0"]);
    expect(lines(peers, null)).toEqual([]);
    expect(lines(peers, "dev", "1.1.0")).toEqual(["device:phone 1.0.0>1.1.0"]);
  });

  it("leaves devices and servers that refuse to sync to the sync section", () => {
    const peers = builds([build("phone", "1.0.0", "android"), build("anchor", "1.0.0", "server")], { version: "1.0.0", observedAtMs: SEEN_MS });
    const versions = {
      ...NO_SYNC_VERSION_PROBLEMS,
      olderDevices: [{ deviceId: "phone", deviceLabel: "phone", ownDevice: false }],
      serverNeedsUpdate: true,
      relayNeedsUpdate: true,
    };
    expect(lines(peers, "1.3.0", null, versions)).toEqual([]);
  });

  it("notes when a version was seen long ago", () => {
    const old = NOW_MS - STALE_BUILD_AFTER_MS;
    const peers = builds([build("phone", "1.0.0", "android", old), build("desk", "1.0.0", "desktop", old + 1)]);
    expect(lines(peers, "1.3.0")).toEqual(["device:phone 1.0.0>1.3.0 stale", "device:desk 1.0.0>1.3.0"]);
  });

  it("never lists a newer peer and names the newest one as a reason to update this device", () => {
    const peers = builds([build("desk", "1.4.0-beta.1"), build("laptop", "1.4.0")], { version: "1.3.5", observedAtMs: SEEN_MS });
    expect(lines(peers, "1.3.0")).toEqual([]);
    expect(newerPeerBuild(peers, "1.3.0")).toEqual({ device: peers.devices[1].device, version: "1.4.0" });
    expect(newerPeerBuild(builds([], { version: "1.3.1", observedAtMs: SEEN_MS }), "1.3.0")).toEqual({ device: null, version: "1.3.1" });
    expect(newerPeerBuild(peers, "1.4.0")).toBeNull();
    expect(newerPeerBuild(peers, null)).toBeNull();
    expect(newerPeerBuild(builds([build("odd", "nightly")]), "1.3.0")).toBeNull();
  });
});

describe("cliUpdateName", () => {
  it("names the row by the CLI product when the label is blank or a default", () => {
    expect(cliUpdateName("Claude Code", "", "Anthropic")).toEqual({ product: "Claude Code", instance: null });
    expect(cliUpdateName("Claude Code", "  Claude code ", "Anthropic")).toEqual({ product: "Claude Code", instance: null });
    expect(cliUpdateName("Codex CLI", "OpenAI", "OpenAI")).toEqual({ product: "Codex CLI", instance: null });
    expect(cliUpdateName("Grok Build", "xai", "xAI")).toEqual({ product: "Grok Build", instance: null });
  });

  it("keeps a label the person wrote next to the product", () => {
    expect(cliUpdateName("Claude Code", " Work account ", "Anthropic")).toEqual({ product: "Claude Code", instance: "Work account" });
    expect(cliUpdateName("Cursor CLI", "Cursor", "Cursor")).toEqual({ product: "Cursor CLI", instance: null });
    expect(cliUpdateName("OpenCode", "OpenCode local", "OpenCode")).toEqual({ product: "OpenCode", instance: "OpenCode local" });
  });
});
