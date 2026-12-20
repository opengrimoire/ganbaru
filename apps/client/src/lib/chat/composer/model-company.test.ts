import { describe, expect, it } from "vitest";
import type { ProviderModel } from "$lib/chat/contracts";
import {
  compareCompanyModels,
  formatModelDisplayName,
  integrationCompany,
  modelCompany,
  modelCompanyForIdentity,
  type ModelCompanyId,
} from "./model-company";

function model(id: string, displayName = id): ProviderModel {
  return {
    id,
    displayName,
    description: null,
    contextLimit: null,
    availability: "available",
    capabilities: [],
    options: [],
  };
}

describe("Chat model companies", () => {
  it("maps single-company execution integrations to their companies", () => {
    expect(integrationCompany("codex").name).toBe("OpenAI");
    expect(integrationCompany("claude").name).toBe("Anthropic");
    expect(integrationCompany("google").name).toBe("Google");
    expect(integrationCompany("github").name).toBe("GitHub");
    expect(integrationCompany("kiro").name).toBe("Kiro");
    expect(integrationCompany("meta").name).toBe("Meta");
    expect(integrationCompany("pi").name).toBe("Pi");
    expect(integrationCompany("grok").name).toBe("xAI");
    expect(integrationCompany("opencode").name).toBe("OpenCode");
  });

  it("groups unrecognized generic ACP agent models under the protocol", () => {
    expect(integrationCompany("acp").name).toBe("ACP");
    expect(modelCompany("acp", model("agent-small")).id).toBe("acp");
    expect(modelCompany("acp", model("claude-sonnet-4-5")).id).toBe("anthropic");
    expect(modelCompanyForIdentity("acp", null).id).toBe("acp");
  });

  it("infers companies from stored model identities without a catalog row", () => {
    expect(modelCompanyForIdentity("opencode", "google/gemini-3-pro").id).toBe("google");
    expect(modelCompanyForIdentity("github", "claude-sonnet-4.5").id).toBe("anthropic");
    expect(modelCompanyForIdentity("kiro", "auto").id).toBe("kiro");
    expect(modelCompanyForIdentity("opencode", "muse-spark-1.3").id).toBe("meta");
    expect(modelCompanyForIdentity("pi", "anthropic/claude-opus-5.5").id).toBe("anthropic");
    expect(modelCompanyForIdentity("pi", "lmstudio/local").id).toBe("pi");
    expect(modelCompanyForIdentity("opencode", "anthropic/claude-opus-5").id).toBe("anthropic");
  });

  it("classifies models exposed through multi-vendor integrations", () => {
    expect(modelCompany("grok", model("anthropic/claude-opus-4-1")).name).toBe("Anthropic");
    expect(modelCompany("grok", model("gpt-5.4")).name).toBe("OpenAI");
    expect(modelCompany("opencode", model("google/gemini-2.5-pro")).name).toBe("Google");
    expect(modelCompany("opencode", model("qwen3-coder")).name).toBe("Alibaba");
    expect(modelCompany("grok", model("composer-2")).name).toBe("xAI");
  });

  it("formats provider display names without hyphens and with an OpenAI line before its version", () => {
    expect(formatModelDisplayName("GPT-5.6-Sol")).toBe("Sol 5.6");
    expect(formatModelDisplayName("GPT-6-Luna")).toBe("Luna 6");
    expect(formatModelDisplayName("GPT-5 mini")).toBe("mini 5");
    expect(formatModelDisplayName("GPT-5")).toBe("GPT 5");
    expect(formatModelDisplayName("5.6 Sol")).toBe("Sol 5.6");
    expect(formatModelDisplayName("GPT Image 1")).toBe("GPT Image 1");
    expect(formatModelDisplayName("gpt-oss-120b")).toBe("gpt oss 120b");
    expect(formatModelDisplayName("Claude-Sonnet-4.5")).toBe("Claude Sonnet 4.5");
  });

  it("orders OpenAI models newest-first and strongest-first within a generation", () => {
    expect(sorted("openai", [
      model("gpt-5.3-codex-spark", "GPT-5.3-Codex-Spark"),
      model("gpt-5.6-terra", "GPT-5.6-Terra"),
      model("gpt-5.5", "GPT-5.5"),
      model("gpt-5.6-luna", "GPT-5.6-Luna"),
      model("gpt-5.6-sol", "GPT-5.6-Sol"),
      model("gpt-5.6-astra", "GPT-5.6-Astra"),
    ])).toEqual([
      "gpt-5.6-astra",
      "gpt-5.6-sol",
      "gpt-5.6-terra",
      "gpt-5.6-luna",
      "gpt-5.5",
      "gpt-5.3-codex-spark",
    ]);
  });

  it("orders Anthropic by capability family and newest version within each family", () => {
    expect(sorted("anthropic", [
      model("haiku", "Haiku 4.5"),
      model("sonnet", "Sonnet 5"),
      model("opus-old", "Opus 4.7"),
      model("opus", "Opus 4.8"),
      model("fable", "Fable 5.2"),
    ])).toEqual(["fable", "opus", "opus-old", "sonnet", "haiku"]);
    expect(modelCompany("grok", model("claude-fable-5-thinking-high", "Fable 5 Thinking High")).id).toBe("anthropic");
  });

  it("keeps Grok Build ahead of general and retired coding families", () => {
    expect(sorted("xai", [
      model("grok-code-fast-1"),
      model("grok-4.3"),
      model("grok-build-0.1"),
    ])).toEqual(["grok-build-0.1", "grok-4.3", "grok-code-fast-1"]);
  });
});

function sorted(companyId: ModelCompanyId, models: ProviderModel[]): string[] {
  return models.sort((left, right) => compareCompanyModels(companyId, left, right)).map((entry) => entry.id);
}
