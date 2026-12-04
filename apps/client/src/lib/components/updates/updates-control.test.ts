import { describe, expect, it } from "vitest";
import type { ProviderInstanceRead, ProviderUpdateRead } from "$lib/chat/contracts";
import {
  appUpdatePending,
  cliUpdateEntries,
  offersUpdateAll,
  runCliUpdateSteps,
  runnableCliUpdates,
  syncGapStartsUpdateCheck,
  syncUpdateNeed,
} from "./updates-control";
import { NO_SYNC_VERSION_PROBLEMS } from "$lib/api/sync";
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
  return { instanceId, currentVersion: "1.0.0", latestVersion: "1.1.0", updateCommand: "cli update", runsInApp: true };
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
