import { describe, expect, it } from "vitest";
import { acpRegistryAgentSetup, searchAcpRegistry } from "./acp-registry";
import type { AcpRegistryAgentRead, AcpRegistryRead } from "./contracts";
import { createProviderSetupDraft, validateProviderSetup } from "./provider-setup";
import { parseAcpRegistryIcons, parseAcpRegistryRead } from "./validation";

const compare = new Intl.Collator("en").compare;

function agent(overrides: Partial<AcpRegistryAgentRead> = {}): AcpRegistryAgentRead {
  return {
    id: "example-agent",
    name: "Example Agent",
    version: "1.2.3",
    description: "Writes code.",
    authors: ["Example"],
    license: "MIT",
    pageUrl: "https://example.com/agent",
    installedPath: null,
    program: "example",
    launchArguments: ["acp"],
    environment: { EXAMPLE_ACP: "1" },
    installCommand: "npm install --global --ignore-scripts example@1.2.3",
    ...overrides,
  };
}

function registry(overrides: Partial<AcpRegistryRead> = {}): AcpRegistryRead {
  return {
    fetchedAtMs: 1_000,
    stale: false,
    agents: [agent({ id: "zed", name: "Zèbre Code" }), agent()],
    familyAgents: [{ id: "claude-acp", name: "Claude Agent", familyId: "claude" }],
    ...overrides,
  };
}

describe("searching the ACP registry", () => {
  it("lists every agent by name and leaves out the ones with their own provider", () => {
    const matches = searchAcpRegistry(registry(), "  ", compare);
    expect(matches.agents.map((entry) => entry.name)).toEqual(["Example Agent", "Zèbre Code"]);
    expect(matches.familyAgents).toEqual([]);
  });

  it("matches words in any order without case or accents", () => {
    expect(searchAcpRegistry(registry(), "code ZEBRE", compare).agents.map((entry) => entry.id)).toEqual(["zed"]);
  });

  it("names the provider of an agent that has its own", () => {
    const matches = searchAcpRegistry(registry(), "agent", compare);
    expect(matches.agents.map((entry) => entry.id)).toEqual(["example-agent"]);
    expect(matches.familyAgents.map((entry) => entry.familyId)).toEqual(["claude"]);
  });
});

describe("adding a registry agent", () => {
  it("fills a valid generic ACP configuration that remembers the agent", () => {
    const setup = acpRegistryAgentSetup(agent());
    expect(setup).toMatchObject({
      familyId: "acp",
      label: "Example Agent",
      executable: "example",
      launchArguments: ["acp"],
      environment: [{ name: "EXAMPLE_ACP", valueType: "text", value: "1" }],
      providerConfig: { schemaVersion: 1, value: { registryAgentId: "example-agent" } },
    });
    const draft = { ...createProviderSetupDraft(), ...setup, instanceId: "example-agent" };
    expect(validateProviderSetup(draft, new Set(), null).valid).toBe(true);
  });

  it("points at the program this device already has", () => {
    expect(acpRegistryAgentSetup(agent({ installedPath: "/opt/example" })).executable).toBe("/opt/example");
  });
});

describe("reading the ACP registry", () => {
  it("accepts what the app returns", () => {
    expect(parseAcpRegistryRead(registry())).toEqual(registry());
  });

  it("refuses a vendor page without https", () => {
    expect(() => parseAcpRegistryRead(registry({ agents: [agent({ pageUrl: "http://example.com" })] }))).toThrow(/https/);
  });

  it("accepts only image data as an icon", () => {
    const icon = "data:image/svg+xml;base64,PHN2Zy8+";
    expect(parseAcpRegistryIcons({ zed: icon })).toEqual({ zed: icon });
    expect(() => parseAcpRegistryIcons({ zed: "https://example.com/icon.svg" })).toThrow(/image data/);
  });
});
