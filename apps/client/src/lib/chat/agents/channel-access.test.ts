import { describe, expect, it } from "vitest";
import type { ChatAgentResolvedAccessRead, ProviderModel } from "$lib/chat/contracts";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import {
  chatAccessOptions,
  chatAccessSourceLabel,
  chatAgentBehaviorLine,
  chatAgentDefaultModelId,
  chatScopeSourceLine,
  effectiveAccessEditsFiles,
  ownAccessAvailable,
} from "./channel-access";

const tEn: Translate = ((key, ...args) => translateFromPartialCatalog(en, key, ...args)) as Translate;
const tEs: Translate = ((key, ...args) => translateFromPartialCatalog(es, key, ...args)) as Translate;

function resolved(overrides: Partial<ChatAgentResolvedAccessRead> = {}): ChatAgentResolvedAccessRead {
  return {
    agentId: "agent-1",
    requested: "ask",
    effective: "ask",
    downgradeReason: null,
    installed: true,
    ownOffered: true,
    ...overrides,
  };
}

describe("effectiveAccessEditsFiles", () => {
  it("allows edits only at levels that edit files", () => {
    expect(effectiveAccessEditsFiles("talk")).toBe(false);
    expect(effectiveAccessEditsFiles("read")).toBe(false);
    expect(effectiveAccessEditsFiles(null)).toBe(false);
    expect(effectiveAccessEditsFiles("edit_only")).toBe(true);
    expect(effectiveAccessEditsFiles("ask")).toBe(true);
    expect(effectiveAccessEditsFiles("own")).toBe(true);
  });
});

describe("ownAccessAvailable", () => {
  it("stays available at scopes without agent information and in channels without installed agents", () => {
    expect(ownAccessAvailable(null)).toBe(true);
    expect(ownAccessAvailable([])).toBe(true);
    expect(ownAccessAvailable([resolved({ installed: false, ownOffered: false })])).toBe(true);
  });

  it("needs one installed agent that can confine its commands", () => {
    expect(ownAccessAvailable([resolved({ ownOffered: false })])).toBe(false);
    expect(ownAccessAvailable([resolved({ ownOffered: false }), resolved({ agentId: "agent-2" })])).toBe(true);
    expect(ownAccessAvailable([
      resolved({ ownOffered: false }),
      resolved({ agentId: "agent-2", installed: false, ownOffered: false }),
    ])).toBe(false);
  });
});

describe("chatAccessOptions", () => {
  it("lists the four levels narrowest first with one-sentence descriptions in both languages", () => {
    for (const t of [tEn, tEs]) {
      const options = chatAccessOptions(t, { ownAvailable: true, markDefault: false });
      expect(options.map((option) => option.value)).toEqual(["talk", "read", "ask", "own"]);
      for (const option of options) {
        expect(option.label).not.toMatch(/^chat\./u);
        expect(option.description.trim().split(/[.!?](\s|$)/u).filter((part) => part.trim()).length).toBe(1);
        expect(option.description).not.toMatch(/focus|enfoque/iu);
        expect(option.disabled).toBe(false);
      }
    }
  });

  it("disables only Work on their own when this device cannot confine commands", () => {
    const options = chatAccessOptions(tEn, { ownAvailable: false, markDefault: false });
    expect(options.filter((option) => option.disabled).map((option) => option.value)).toEqual(["own"]);
  });

  it("marks the default level only when asked", () => {
    expect(chatAccessOptions(tEn, { ownAvailable: true, markDefault: true }).map((option) => option.label)).toEqual([
      "Talk only",
      "Read only",
      "Ask before commands",
      "Work on their own (default)",
    ]);
    expect(chatAccessOptions(tEn, { ownAvailable: true, markDefault: false })[3]?.label).toBe("Work on their own");
  });
});

describe("chatAccessSourceLabel", () => {
  it("names each scope a resolved access comes from", () => {
    expect(chatAccessSourceLabel(tEn, "project")).toBe("From project");
    expect(chatAccessSourceLabel(tEn, "app")).toBe("From app settings");
    expect(chatAccessSourceLabel(tEn, "channel")).toBe("Set for this channel");
    expect(chatAccessSourceLabel(tEs, "app")).toBe("De la configuración de la app");
  });
});

describe("chatScopeSourceLine", () => {
  it("names the inherited source while a scope follows its parent", () => {
    expect(chatScopeSourceLine(tEn, "channel", null, "project")).toBe("From project");
    expect(chatScopeSourceLine(tEn, "channel", null, "app")).toBe("From app settings");
    expect(chatScopeSourceLine(tEn, "project", null, "app")).toBe("From app settings");
  });

  it("says the scope sets its own access once it chooses one", () => {
    expect(chatScopeSourceLine(tEn, "channel", "read", "project")).toBe("Set for this channel");
    expect(chatScopeSourceLine(tEn, "project", "own", "app")).toBe("Set for this project");
    expect(chatScopeSourceLine(tEs, "project", "talk", "app")).toBe("Definido para este proyecto");
  });
});

describe("chatAgentBehaviorLine", () => {
  it("describes the level an agent works at when nothing narrows it", () => {
    expect(chatAgentBehaviorLine(tEn, resolved(), "Claude")).toBe("Asks before every command");
    expect(chatAgentBehaviorLine(tEn, resolved({ requested: "talk", effective: "talk" }), "Claude")).toBe("Replies from the channel alone");
    expect(chatAgentBehaviorLine(tEn, resolved({ requested: "own", effective: "own" }), "Claude"))
      .toBe("Runs commands without asking, confined to the project's folders");
  });

  it("names the provider and the reason for every downgrade", () => {
    expect(chatAgentBehaviorLine(tEn, resolved({ effective: "read", downgradeReason: "cannot_ask_before_commands" }), "xAI"))
      .toBe("Read only here: xAI cannot ask before commands");
    expect(chatAgentBehaviorLine(tEn, resolved({ effective: "edit_only", downgradeReason: "cannot_ask_before_commands" }), "Grok"))
      .toBe("Edits files without running commands here: Grok cannot ask before commands");
    expect(chatAgentBehaviorLine(tEn, resolved({ requested: "own", effective: "ask", downgradeReason: "cannot_confine_commands" }), "Codex"))
      .toBe("Asks before every command here: Codex cannot confine commands");
    expect(chatAgentBehaviorLine(tEs, resolved({ effective: "read", downgradeReason: "cannot_ask_before_commands" }), "xAI"))
      .toBe("Solo lectura aquí: xAI no puede preguntar antes de los comandos");
  });

  it("says when an agent cannot work here at all", () => {
    expect(chatAgentBehaviorLine(tEn, resolved({ requested: "talk", effective: null, downgradeReason: "cannot_isolate" }), "xAI"))
      .toBe("Cannot work here on this device: xAI cannot work without the project's folders");
    expect(chatAgentBehaviorLine(tEn, resolved({ effective: null }), "xAI")).toBe("Cannot work here on this device");
  });

  it("puts a missing installation before any level", () => {
    expect(chatAgentBehaviorLine(tEn, resolved({ installed: false, effective: null }), "Codex"))
      .toBe("Not installed on this device: work waits for Start here");
  });
});

function model(id: string, displayName: string): ProviderModel {
  return { id, displayName, description: null, contextLimit: null, availability: "available", capabilities: [], options: [] };
}

describe("chatAgentDefaultModelId", () => {
  const catalog = { models: [model("claude-opus-5-5", "Opus 5.5")], recommendedModelId: "claude-opus-5-5" };

  it("keeps the agent's own model when the catalog lacks it, so another model never stands in for it", () => {
    expect(chatAgentDefaultModelId({ providerManagedModel: false, modelId: "claude-opus-4" }, catalog)).toBe("claude-opus-4");
  });

  it("uses the recommended model for an agent without one", () => {
    expect(chatAgentDefaultModelId({ providerManagedModel: false, modelId: null }, catalog)).toBe("claude-opus-5-5");
    expect(chatAgentDefaultModelId(null, null)).toBeNull();
  });
});
