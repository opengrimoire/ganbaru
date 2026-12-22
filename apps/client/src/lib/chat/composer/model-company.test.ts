import { describe, expect, it } from "vitest";
import type { ProviderModel } from "$lib/chat/contracts";
import {
  integrationCompany,
  modelCompany,
  modelCompanyForIdentity,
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
});
