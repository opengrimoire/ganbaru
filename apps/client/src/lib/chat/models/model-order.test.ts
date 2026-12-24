import { describe, expect, it } from "vitest";
import type { OfferedModel } from "./model-lines";
import { isProviderRoute, orderedFamilyLines, sortCompanyModels } from "./model-order";

function offered(displayName: string, id = displayName.toLowerCase().replaceAll(" ", "-")): OfferedModel {
  return { id, displayName, availability: "available" };
}

function sorted(familyId: string, companyId: string, names: readonly string[]): string[] {
  return sortCompanyModels(familyId, companyId, names.map((name) => offered(name))).map((model) => model.displayName);
}

describe("companies with ranked lines", () => {
  it("goes line by line, each newest first", () => {
    expect(sorted("claude", "anthropic", ["Haiku 5.5", "Opus 5.5", "Sonnet 5.6", "Opus 5.6", "Mythos 1", "Fable 5.2"]))
      .toEqual(["Mythos 1", "Fable 5.2", "Opus 5.6", "Opus 5.5", "Sonnet 5.6", "Haiku 5.5"]);
    expect(sorted("codex", "openai", ["GPT-6 Luna", "GPT-6.1 Terra", "GPT-6.2 Sol", "GPT-5.6 Sol", "GPT-6.3 Astra"]))
      .toEqual(["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-5.6 Sol", "GPT-6.1 Terra", "GPT-6 Luna"]);
  });

  it("puts older names of no line after the lines, newest first", () => {
    expect(sorted("codex", "openai", ["GPT-5.3 Codex Spark", "GPT-5.4", "GPT-6 Luna", "GPT-5.4 mini", "GPT-5.5"]))
      .toEqual(["GPT-6 Luna", "GPT-5.5", "GPT-5.4", "GPT-5.4 mini", "GPT-5.3 Codex Spark"]);
  });

  it("puts the plain model before its variants", () => {
    expect(sorted("codex", "openai", ["GPT-6.2 Sol Healthcare", "GPT-6.2 Sol"]))
      .toEqual(["GPT-6.2 Sol", "GPT-6.2 Sol Healthcare"]);
    expect(sorted("meta", "meta", ["Muse Ember 1.1", "Muse Spark 1.3 Contributor", "Muse Spark 1.3", "Muse Wonder 1.0"]))
      .toEqual(["Muse Wonder 1.0", "Muse Spark 1.3", "Muse Spark 1.3 Contributor", "Muse Ember 1.1"]);
  });

  it("orders Grok by version as decimals, with its other products below", () => {
    expect(sorted("grok", "xai", ["Grok Build 0.1", "Grok Code Fast 1", "Grok 4.20 (Reasoning)", "Grok 4.7", "Grok 4.3"]))
      .toEqual(["Grok 4.7", "Grok 4.3", "Grok 4.20 (Reasoning)", "Grok Code Fast 1", "Grok Build 0.1"]);
  });
});

describe("names the table does not know", () => {
  it("leads with a new name that is as new as every known one, in the provider's order", () => {
    expect(sorted("claude", "anthropic", ["Opus 5.6", "Claude Saga 6", "Claude Epic 6", "Haiku 5.5"]))
      .toEqual(["Claude Saga 6", "Claude Epic 6", "Opus 5.6", "Haiku 5.5"]);
    expect(sorted("codex", "openai", ["GPT-6.2 Sol", "GPT Nova"])).toEqual(["GPT Nova", "GPT-6.2 Sol"]);
  });

  it("keeps an older, small, or open-weight one below the lines", () => {
    expect(sorted("codex", "openai", ["gpt-oss-120b", "GPT-7 mini", "GPT-5", "GPT-6.2 Sol"]))
      .toEqual(["GPT-6.2 Sol", "GPT-7 mini", "GPT-5", "gpt-oss-120b"]);
  });
});

describe("a company that ranks its own catalog", () => {
  const catalog = ["Gemini 4 Neon", "Gemini 4 Carbon", "Gemini Helium", "Gemini Hydrogen", "Gemini 3.8 Flash", "Gemini 3.1 Pro"];

  it("keeps the order of its own provider", () => {
    expect(sorted("google", "google", catalog)).toEqual(catalog);
    expect(sorted("google", "google", ["Auto", ...catalog])).toEqual([...catalog, "Auto"]);
  });

  it("uses the table where another provider serves it", () => {
    expect(sorted("opencode", "google", ["Gemini 3.1 Pro", "Gemini 3.8 Flash", "Gemini 4 Carbon", "Gemini 4 Neon"]))
      .toEqual(["Gemini 4 Neon", "Gemini 4 Carbon", "Gemini 3.8 Flash", "Gemini 3.1 Pro"]);
  });

  it("orders its lines by its catalog, and others by the table", () => {
    const models = [offered("Gemini 5 Krypton"), offered("Gemini 4 Carbon"), offered("Gemini 4 Neon")];
    expect(orderedFamilyLines("google", models).slice(0, 4)).toEqual(["krypton", "carbon", "neon", "titanium"]);
    expect(orderedFamilyLines("claude", [offered("Haiku 5.5"), offered("Opus 5.5")]))
      .toEqual(["mythos", "fable", "opus", "sonnet", "haiku"]);
  });
});

describe("companies without lines", () => {
  it("goes by major version, then by strength, then by full version", () => {
    expect(sorted("opencode", "deepseek", ["DeepSeek V3.2", "DeepSeek V4 Flash", "DeepSeek V4", "DeepSeek V4 Pro"]))
      .toEqual(["DeepSeek V4 Pro", "DeepSeek V4", "DeepSeek V4 Flash", "DeepSeek V3.2"]);
    expect(sorted("opencode", "moonshot", ["Kimi K2.6", "Kimi K3.1", "Kimi K3.1 Pro"]))
      .toEqual(["Kimi K3.1 Pro", "Kimi K3.1", "Kimi K2.6"]);
  });

  it("groups models of unknown companies by brand, with routes last", () => {
    expect(sorted("opencode", "opencode", ["GLM-5.1", "Auto", "MiMo V3", "GLM-5.2", "MiMo V3 Pro"]))
      .toEqual(["GLM-5.2", "GLM-5.1", "MiMo V3 Pro", "MiMo V3", "Auto"]);
  });
});

describe("isProviderRoute", () => {
  it("knows the ids that leave the choice to the provider", () => {
    expect(isProviderRoute({ id: "Auto" })).toBe(true);
    expect(isProviderRoute({ id: "auto-1" })).toBe(false);
  });
});
