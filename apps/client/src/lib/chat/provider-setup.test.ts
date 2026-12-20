import { describe, expect, it } from "vitest";
import {
  createProviderSetupDraft,
  isSecretLikeEnvironmentName,
  providerConfigurationFromDraft,
  providerCliSummary,
  providerFamilyDisplayName,
  providerInstanceIdFromLabel,
  storesPlaintextSecret,
  type ProviderEnvironmentDraft,
  validateProviderSetup,
} from "./provider-setup";

const CODEX_HOME = { variable: "CODEX_HOME", reserved: true };

describe("provider setup", () => {
  it("localizes only the generic ACP family label", () => {
    expect(providerFamilyDisplayName({ familyId: "acp", displayName: "ACP agent" }, "Agente ACP")).toBe("Agente ACP");
    expect(providerFamilyDisplayName({ familyId: "opencode", displayName: "OpenCode" }, "Agente ACP")).toBe("OpenCode");
  });

  it("names the program a configuration runs with its version once a probe read it", () => {
    const family = { familyId: "codex", defaultExecutableCandidates: ["codex"] };
    expect(providerCliSummary(family, { configuration: { executable: "C:\\Tools\\codex.exe" }, lastProbe: { version: "1.2.3" } }))
      .toBe("codex.exe 1.2.3");
    expect(providerCliSummary(family, { configuration: { executable: "/usr/bin/codex" }, lastProbe: null })).toBe("codex");
    expect(providerCliSummary(family, { configuration: { executable: " " }, lastProbe: { version: null } })).toBe("codex");
  });

  it("creates stable editable instance IDs from labels", () => {
    expect(providerInstanceIdFromLabel(" Chloé's Codex ")).toBe("chloe-s-codex");
  });

  it("reports duplicate IDs, environment conflicts, and missing secret references by field", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "codex",
      label: "Work",
      instanceId: "work",
      executable: "codex",
      providerHome: "/tmp/codex",
      environment: [
        { key: "one", name: "CODEX_HOME", valueType: "text", value: "/other", credentialReference: "" },
        { key: "two", name: "TOKEN", valueType: "secret", value: "", credentialReference: "" },
      ],
    });
    const result = validateProviderSetup(draft, new Set(["work"]), CODEX_HOME);
    expect(result.valid).toBe(false);
    expect(result.fields.instanceId).toContain("already");
    expect(result.fields["environment.one.name"]).toContain("dedicated home field");
    expect(result.fields["environment.two.value"]).toContain("Store");
  });

  it("keeps provider home variables aligned with the dedicated home field", () => {
    for (const [familyId, name] of [
      ["codex", "CODEX_HOME"],
      ["claude", "CLAUDE_CONFIG_DIR"],
    ] as const) {
      const draft = createProviderSetupDraft();
      Object.assign(draft, {
        familyId,
        label: familyId,
        instanceId: familyId,
        executable: familyId,
        environment: [
          { key: "home", name, valueType: "inherit", value: "", credentialReference: "" },
        ],
      });
      expect(validateProviderSetup(draft, new Set(), { variable: name, reserved: true }).fields["environment.home.name"]).toContain(
        "dedicated home field",
      );
    }
  });

  it("accepts an unreserved home variable only while the home field is empty", () => {
    const home = { variable: "GROK_HOME", reserved: false };
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "grok",
      label: "Grok",
      instanceId: "grok",
      executable: "grok",
      environment: [
        { key: "home", name: "GROK_HOME", valueType: "inherit", value: "", credentialReference: "" },
      ],
    });
    expect(validateProviderSetup(draft, new Set(), home).valid).toBe(true);
    draft.providerHome = "/tmp/grok";
    expect(validateProviderSetup(draft, new Set(), home).fields["environment.home.name"]).toContain("GROK_HOME");
  });

  it("skips blank environment rows and empty launch arguments until they are filled in", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "codex",
      label: "Codex",
      instanceId: "codex",
      executable: "codex",
      launchArguments: ["", "--verbose"],
      environment: [
        { key: "blank", name: "", valueType: "inherit", value: "", credentialReference: "" },
        { key: "partial", name: "", valueType: "text", value: "1", credentialReference: "" },
      ],
    });
    const result = validateProviderSetup(draft, new Set(), null);
    expect(result.fields["environment.blank.name"]).toBeUndefined();
    expect(result.fields["environment.partial.name"]).toBeDefined();

    draft.environment = draft.environment.filter((row) => row.key === "blank");
    expect(validateProviderSetup(draft, new Set(), null).valid).toBe(true);
    const configuration = providerConfigurationFromDraft(draft);
    expect(configuration.environment).toEqual({});
    expect(configuration.launchArguments).toEqual(["--verbose"]);
  });

  it("keeps secret values out of provider configuration", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "codex",
      label: "Codex",
      instanceId: "codex",
      executable: "codex",
      environment: [
        { key: "one", name: "TOKEN", valueType: "secret", value: "not-serialized", credentialReference: "provider:codex:TOKEN" },
      ],
    });
    const configuration = providerConfigurationFromDraft(draft);
    expect(JSON.stringify(configuration)).not.toContain("not-serialized");
    expect(configuration.credentialReferences.TOKEN).toBe("provider:codex:TOKEN");
  });

  it("preserves enabled and model preferences while editing a connection", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "codex",
      label: "Work Codex",
      instanceId: "codex-work",
      executable: "/usr/bin/codex",
    });
    const current = {
      ...providerConfigurationFromDraft(draft),
      enabled: false,
    };

    draft.executable = "/opt/codex/bin/codex";
    const updated = providerConfigurationFromDraft(draft, current);

    expect(updated.executable).toBe("/opt/codex/bin/codex");
    expect(updated.enabled).toBe(false);
  });

  it("requires workspace consent for external OpenCode servers", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "opencode",
      label: "OpenCode",
      instanceId: "opencode",
      executable: "opencode",
      providerConfig: { schemaVersion: 1, value: { mode: "external", serverUrl: "https://example.com" } },
    });
    expect(validateProviderSetup(draft, new Set(), null).fields["providerConfig.confirmExternalWorkspaceAccess"]).toBeDefined();
    draft.providerConfig = { schemaVersion: 1, value: { mode: "external", serverUrl: "https://example.com", confirmExternalWorkspaceAccess: true } };
    expect(validateProviderSetup(draft, new Set(), null).valid).toBe(true);
  });

  it("requires an explicit override for non-loopback OpenCode HTTP", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "opencode",
      label: "OpenCode",
      instanceId: "opencode",
      executable: "opencode",
      providerConfig: { schemaVersion: 1, value: { mode: "external", serverUrl: "http://example.com", confirmExternalWorkspaceAccess: true } },
    });
    expect(validateProviderSetup(draft, new Set(), null).fields["providerConfig.allowInsecureExternalHttp"]).toBeDefined();
    draft.providerConfig = {
      schemaVersion: 1,
      value: {
        mode: "external",
        serverUrl: "http://example.com",
        confirmExternalWorkspaceAccess: true,
        allowInsecureExternalHttp: true,
      },
    };
    expect(validateProviderSetup(draft, new Set(), null).valid).toBe(true);
  });

  it("accepts a loopback HTTP OpenCode server URL", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "opencode",
      label: "OpenCode",
      instanceId: "opencode",
      executable: "opencode",
      providerConfig: { schemaVersion: 1, value: { mode: "external", serverUrl: "http://127.0.0.1:4096", confirmExternalWorkspaceAccess: true } },
    });
    expect(validateProviderSetup(draft, new Set(), null).valid).toBe(true);
  });

  it("rejects the predecessor OpenCode endpoint field", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "opencode",
      label: "OpenCode",
      instanceId: "opencode",
      executable: "opencode",
      providerConfig: { schemaVersion: 1, value: { mode: "external", endpoint: "http://127.0.0.1:4096", confirmExternalWorkspaceAccess: true } },
    });
    expect(validateProviderSetup(draft, new Set(), null).fields["providerConfig.serverUrl"]).toBeDefined();
  });

  it("requires an explicit OpenCode connection mode", () => {
    const draft = createProviderSetupDraft();
    Object.assign(draft, {
      familyId: "opencode",
      label: "OpenCode",
      instanceId: "opencode",
      executable: "opencode",
      providerConfig: { schemaVersion: 1, value: { serverUrl: "https://example.com" } },
    });
    expect(validateProviderSetup(draft, new Set(), null).fields["providerConfig.mode"]).toBeDefined();
  });
});

describe("plaintext secret warning", () => {
  it("matches credential names by whole segment and ignores ordinary limits", () => {
    for (const name of ["OPENAI_API_KEY", "ANTHROPIC_AUTH_TOKEN", "GITHUB_PAT", "client_secret", "DEEPSEEK_APIKEY"]) {
      expect(isSecretLikeEnvironmentName(name)).toBe(true);
    }
    for (const name of ["MAX_THINKING_TOKENS", "CLAUDE_CODE_MAX_OUTPUT_TOKENS", "KEYBOARD_LAYOUT", "AUTHOR_NAME", "PATH", ""]) {
      expect(isSecretLikeEnvironmentName(name)).toBe(false);
    }
  });

  it("warns only for plaintext values and keeps them valid", () => {
    const row = { key: "row-1", name: "OPENAI_API_KEY", valueType: "text" as const, value: "sk-1", credentialReference: "" };
    expect(storesPlaintextSecret(row)).toBe(true);
    expect(storesPlaintextSecret({ ...row, valueType: "inherit" })).toBe(false);
    expect(storesPlaintextSecret({ ...row, valueType: "secret", value: "" })).toBe(false);
    expect(storesPlaintextSecret({ ...row, name: "MAX_THINKING_TOKENS" })).toBe(false);

    const draft = { ...createProviderSetupDraft(), familyId: "cursor", label: "Cursor", instanceId: "cursor", executable: "cursor-agent", environment: [row] };
    expect(validateProviderSetup(draft, new Set(), null).fields["environment.row-1.value"]).toBeUndefined();
  });

  it("accepts a vendor sign-in token only from the inherited environment", () => {
    const row = { key: "row-1", name: "CLAUDE_CODE_OAUTH_TOKEN", valueType: "text" as const, value: "token", credentialReference: "" };
    const errorFor = (environment: ProviderEnvironmentDraft): string | undefined => validateProviderSetup(
      { ...createProviderSetupDraft(), familyId: "claude", label: "Claude", instanceId: "claude", executable: "claude", environment: [environment] },
      new Set(),
      null,
    ).fields["environment.row-1.value"];
    expect(storesPlaintextSecret(row)).toBe(false);
    expect(errorFor(row)).toBeDefined();
    expect(errorFor({ ...row, valueType: "secret", value: "", credentialReference: "stored" })).toBeDefined();
    expect(errorFor({ ...row, valueType: "inherit", value: "" })).toBeUndefined();
  });
});
