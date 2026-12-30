import { describe, expect, it } from "vitest";
import type {
  ChatAgentKind,
  ChatAiAgentRead,
  ChatDeviceProviderStatusRead,
  ChatSettingsRead,
  ProbeState,
  ProviderInstanceRead,
  ProviderModel,
} from "$lib/chat/contracts";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { agentModelState, agentNote, agentSetupNote, agentsWithoutModel, channelAgentModels } from "./agent-model";

const NOW = "2026-12-21T12:00:00Z";
const FAMILY = "google";

function model(id: string, displayName: string, availability: ProviderModel["availability"] = "available"): ProviderModel {
  return { id, displayName, description: null, contextLimit: null, availability, capabilities: [], options: [] };
}

const NEON = model("gemini-4-neon", "Gemini 4 Neon");
const HELIUM = model("gemini-helium", "Gemini Helium");

interface AgentParts extends Partial<Omit<ChatAiAgentRead, "participant" | "latestPolicy">> {
  id?: string;
  modelId?: string | null;
  providerManagedModel?: boolean;
  archivedAt?: string | null;
}

function agent(displayName: string, agentKind: ChatAgentKind, parts: AgentParts = {}): ChatAiAgentRead {
  const { id = `agent:${displayName}`, modelId = null, providerManagedModel = false, archivedAt = null, ...rest } = parts;
  return {
    participant: {
      id,
      kind: "ai_agent",
      displayName,
      avatar: { schemaVersion: 1, value: {} },
      revision: 1,
      archivedAt,
    },
    providerFamilyId: FAMILY,
    agentKind,
    localProviderInstanceId: FAMILY,
    configurationState: "healthy",
    latestPolicy: agentKind === "line" ? null : {
      id: `policy:${displayName}`,
      agentId: id,
      revision: 1,
      providerManagedModel,
      modelId,
      modelOptions: [],
      providerOptions: { schemaVersion: 1, value: {} },
      interactionMode: "build",
      createdAt: NOW,
    },
    channelCount: 1,
    activeAssignmentCount: 0,
    hiddenAt: null,
    deviceProviderStatus: null,
    ...rest,
  };
}

interface ProviderParts {
  state?: ProbeState;
  enabled?: boolean;
  stale?: boolean;
}

function settings(models: ProviderModel[] | null, parts: ProviderParts = {}, familyId = FAMILY): Pick<ChatSettingsRead, "providerInstances"> {
  const instance: ProviderInstanceRead = {
    configuration: {
      schemaVersion: 1,
      instanceId: familyId,
      familyId,
      label: familyId,
      enabled: parts.enabled ?? true,
      executable: familyId,
      providerHome: null,
      launchArguments: [],
      environment: {},
      credentialReferences: {},
      providerConfig: { schemaVersion: 1, value: {} },
    },
    runtimeReview: [],
    lastProbe: {
      instanceId: familyId,
      state: parts.state ?? "healthy",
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
      checkedAt: NOW,
      detail: null,
      versionAdmission: null,
      agentMinimumVersion: null,
      updateCommand: null,
    },
    lastSuccessfulProbeAt: null,
    modelCatalog: models && {
      instanceId: familyId,
      models,
      recommendedModelId: null,
      source: "provider",
      discoveredAt: NOW,
      stale: parts.stale ?? false,
    },
    usageLimits: null,
    lastUsedAt: null,
    duplicateOf: null,
  };
  return { providerInstances: [instance] };
}

const argon = agent("Argon 4", "model", { modelId: "gemini-4-argon" });
const argonLine = agent("Argon", "line");

describe("agentModelState", () => {
  it("finds a model that left the catalog and keeps one that is still in it", () => {
    const neon = agent("Neon 4", "model", { modelId: NEON.id });
    expect(agentModelState(argon, settings([NEON, HELIUM]))).toBe("missing");
    expect(agentModelState(neon, settings([NEON, HELIUM]))).toBe("offered");
  });

  it("keeps a model the catalog still lists but the account cannot use now", () => {
    const listed = model("gemini-4-argon", "Gemini 4 Argon", "unavailable");
    expect(agentModelState(argon, settings([NEON, listed]))).toBe("offered");
  });

  it.each<[string, ReturnType<typeof settings>]>([
    ["no catalog", settings(null)],
    ["an empty catalog", settings([])],
    ["a stale catalog", settings([NEON], { stale: true })],
    ["a signed-out account", settings([NEON], { state: "authentication_required" })],
    ["a provider that is off", settings([NEON], { enabled: false })],
    ["another provider's catalog", settings([NEON], {}, "claude")],
  ])("says nothing from %s", (_, read) => {
    expect(agentModelState(argon, read)).toBe("unknown");
  });

  it("moves a line to its newest model and loses it only when no model of the line is left", () => {
    expect(agentModelState(argonLine, settings([NEON, model("gemini-5-argon", "Gemini 5 Argon")]))).toBe("offered");
    expect(agentModelState(argonLine, settings([NEON]))).toBe("missing");
  });

  it("misses a built-in line the account's plan leaves out", () => {
    const fable = agent("Fable", "line", { providerFamilyId: "claude", localProviderInstanceId: "claude" });
    expect(agentModelState(fable, settings([model("claude-sonnet-5-6", "Sonnet 5.6")], {}, "claude"))).toBe("missing");
  });

  it("follows the line a person's own agent stores", () => {
    const reviewer = agent("Reviewer", "custom", { modelId: "argon" });
    expect(agentModelState(reviewer, settings([NEON]))).toBe("missing");
    expect(agentModelState(reviewer, settings([NEON, model("gemini-4-argon", "Gemini 4 Argon")]))).toBe("offered");
  });

  it("never loses a model the provider chooses", () => {
    const managed = agent("Helper", "custom", { providerManagedModel: true });
    expect(agentModelState(managed, settings([NEON]))).toBe("offered");
  });

  it("says nothing about another person's agent", () => {
    const published = { ...argon, participant: { ...argon.participant, id: `agent-of:${"a".repeat(32)}:${"0".repeat(32)}` } };
    expect(agentModelState(published, settings([NEON]))).toBe("unknown");
  });

  it("reads what the desktop shares on a device without the provider, unless models were left out", () => {
    const shared = (parts: Partial<ChatDeviceProviderStatusRead>) => agent("Argon 4", "model", {
      modelId: "gemini-4-argon",
      localProviderInstanceId: null,
      deviceProviderStatus: { deviceId: "device:desk", available: true, models: [NEON], modelsPartial: false, usageLimits: null, ...parts },
    });
    const state = (phone: ChatAiAgentRead) => agentModelState(phone, settings(null, {}, "none"));
    expect(state(shared({}))).toBe("missing");
    expect(state(shared({ modelsPartial: true }))).toBe("unknown");
    expect(state(shared({ available: false }))).toBe("unknown");
    expect(state(shared({ models: [] }))).toBe("unknown");
  });
});

describe("agentsWithoutModel", () => {
  it("finds only the agents whose model the account does not offer", () => {
    const neon = agent("Neon 4", "model", { modelId: NEON.id });
    expect([...agentsWithoutModel([argon, argonLine, neon], settings([NEON]))])
      .toEqual([argon.participant.id, argonLine.participant.id]);
  });

  it("finds none before the settings load", () => {
    expect(agentsWithoutModel([argon], null).size).toBe(0);
  });
});

describe("agentNote", () => {
  const tEn: Translate = ((key, ...args) => translateFromPartialCatalog(en, key, ...args)) as Translate;
  const tEs: Translate = ((key, ...args) => translateFromPartialCatalog(es, key, ...args)) as Translate;
  const withoutModel = new Set([argon.participant.id]);

  it("notes only an agent whose model the account does not offer", () => {
    expect(agentNote(tEn, argon, withoutModel, true)).toBe("Not available on your account");
    expect(agentNote(tEs, argon, withoutModel, true)).toBe("No disponible en tu cuenta");
    expect(agentNote(tEn, argonLine, withoutModel, true)).toBeNull();
  });

  it("asks for setup only on a device that runs the work itself", () => {
    const unconfigured = agent("Neon 4", "model", { configurationState: "provider_unavailable" });
    expect(agentNote(tEn, unconfigured, withoutModel, true)).toBe("Needs setup");
    expect(agentNote(tEn, unconfigured, withoutModel, false)).toBeNull();
  });

  it("leaves the missing model to the mark on rows that show only the setup note", () => {
    expect(agentSetupNote(tEn, argon, true)).toBeNull();
    expect(agentSetupNote(tEn, agent("Neon 4", "model", { configurationState: "provider_unavailable" }), true)).toBe("Needs setup");
  });
});

describe("channelAgentModels", () => {
  it("reports only agents that are on and in a channel", () => {
    const elsewhere = agent("Argon 3", "model", { modelId: "gemini-3-argon", channelCount: 0 });
    const off = agent("Argon 2", "model", { modelId: "gemini-2-argon", archivedAt: NOW });
    const read = channelAgentModels([argon, elsewhere, off, agent("Neon", "line")], settings([NEON]));
    expect(read.withdrawn).toEqual([{ agentId: argon.participant.id, name: "Argon 4", iconFamilyId: "google" }]);
    expect(read.undecided).toEqual([]);
  });

  it("reports a built-in line only when an agent of its models shows that the account offered it", () => {
    const claude = { providerFamilyId: "claude", localProviderInstanceId: "claude" };
    const fable = agent("Fable", "line", claude);
    const fableModel = agent("Fable 5.2", "model", { ...claude, modelId: "claude-fable-5-2", archivedAt: NOW });
    const read = settings([model("claude-sonnet-5-6", "Sonnet 5.6")], {}, "claude");
    expect(channelAgentModels([fable], read)).toEqual({ withdrawn: [], undecided: [] });
    expect(channelAgentModels([fable, fableModel], read).withdrawn.map(({ name }) => name)).toEqual(["Fable"]);
  });

  it("keeps apart the agents no catalog can judge", () => {
    expect(channelAgentModels([argon], settings([NEON], { state: "authentication_required" })))
      .toEqual({ withdrawn: [], undecided: [argon.participant.id] });
  });
});
