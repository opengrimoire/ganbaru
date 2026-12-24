import { describe, expect, it } from "vitest";
import type { ChatAgentKind, ProviderInstanceRead, ProviderModel } from "$lib/chat/contracts";
import { agentsInSettingsOrder } from "./agent-order";

const NOW_MS = Date.parse("2026-12-03T12:00:00Z");

function model(id: string, displayName: string): ProviderModel {
  return { id, displayName, description: null, contextLimit: null, availability: "available", capabilities: [], options: [] };
}

function agent(displayName: string, agentKind: ChatAgentKind, providerFamilyId: string, modelId: string | null = null) {
  return {
    agentKind,
    providerFamilyId,
    latestPolicy: modelId ? { modelId } : null,
    participant: {
      id: `agent:${providerFamilyId}:${displayName}`,
      kind: "ai_agent" as const,
      displayName,
      avatar: { schemaVersion: 1, value: {} },
      revision: 1,
      archivedAt: null,
    },
  };
}

function provider(instanceId: string, familyId: string, models: ProviderModel[] | null): ProviderInstanceRead {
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
    lastProbe: null,
    lastSuccessfulProbeAt: null,
    modelCatalog: models
      ? { instanceId, models, recommendedModelId: null, source: "provider", discoveredAt: "2026-12-03T11:00:00Z", stale: false }
      : null,
    usageLimits: null,
    lastUsedAt: null,
    duplicateOf: null,
  };
}

const compare = (left: string, right: string) => left.localeCompare(right, "en");
const names = (agents: readonly { participant: { displayName: string } }[]) => agents.map((entry) => entry.participant.displayName);

describe("agentsInSettingsOrder", () => {
  it("lists families in picker order, the configured family before one without a provider", () => {
    const ordered = agentsInSettingsOrder(
      [agent("Sol", "line", "codex"), agent("Opus", "line", "claude")],
      [{ familyId: "codex" }, { familyId: "claude" }],
      [provider("claude-main", "claude", null)],
      NOW_MS,
      compare,
    );
    expect(names(ordered)).toEqual(["Opus", "Sol"]);
  });

  it("orders a family's line agents, then named agents by name, then model agents in catalog order", () => {
    const catalog = [model("claude-sonnet-5-5", "Sonnet 5.5"), model("claude-opus-5-5", "Opus 5.5"), model("claude-haiku-5", "Haiku 5")];
    const ordered = agentsInSettingsOrder(
      [
        agent("Sonnet 5.5", "model", "claude", "claude-sonnet-5-5"),
        agent("Zed", "custom", "claude", "claude-opus-5-5"),
        agent("Haiku", "line", "claude"),
        agent("Opus 5.5", "model", "claude", "claude-opus-5-5"),
        agent("Ada", "custom", "claude", "claude-haiku-5"),
        agent("Opus", "line", "claude"),
        agent("Haiku 5", "model", "claude", "claude-haiku-5"),
      ],
      [{ familyId: "claude" }],
      [provider("claude-main", "claude", catalog)],
      NOW_MS,
      compare,
    );
    expect(names(ordered)).toEqual(["Opus", "Haiku", "Ada", "Zed", "Opus 5.5", "Sonnet 5.5", "Haiku 5"]);
  });

  it("orders model agents by name when no provider of the family has a catalog, and puts uncataloged models last", () => {
    const withoutCatalog = agentsInSettingsOrder(
      [agent("Sonnet 5.5", "model", "claude", "claude-sonnet-5-5"), agent("Haiku 5", "model", "claude", "claude-haiku-5")],
      [{ familyId: "claude" }],
      [provider("claude-main", "claude", null)],
      NOW_MS,
      compare,
    );
    expect(names(withoutCatalog)).toEqual(["Haiku 5", "Sonnet 5.5"]);

    const partly = agentsInSettingsOrder(
      [agent("Retired", "model", "claude", "claude-retired"), agent("Sonnet 5.5", "model", "claude", "claude-sonnet-5-5")],
      [{ familyId: "claude" }],
      [provider("claude-main", "claude", [model("claude-sonnet-5-5", "Sonnet 5.5")])],
      NOW_MS,
      compare,
    );
    expect(names(partly)).toEqual(["Sonnet 5.5", "Retired"]);
  });

  it("keeps agents of a family the settings do not describe, after every described family", () => {
    const ordered = agentsInSettingsOrder(
      [agent("Mystery", "custom", "unknown"), agent("Opus", "line", "claude")],
      [{ familyId: "claude" }],
      [],
      NOW_MS,
      compare,
    );
    expect(names(ordered)).toEqual(["Opus", "Mystery"]);
  });
});
