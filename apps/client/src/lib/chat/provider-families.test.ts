import { describe, expect, it } from "vitest";
import desktopCapability from "../../../src-tauri/capabilities/desktop.json?raw";
import { integrationCompany } from "./composer/model-company";
import { KNOWN_PROVIDER_FAMILIES } from "./contracts";
import { defaultProviderConfiguration, PROVIDER_FAMILIES, providerDocLink } from "./provider-families";
import { providerIcon } from "./provider-icons";

describe("provider families", () => {
  it("draws a logo for every family and for the company it presents", () => {
    for (const familyId of KNOWN_PROVIDER_FAMILIES) {
      expect(providerIcon(familyId)?.paths.length).toBeGreaterThan(0);
      expect(providerIcon(integrationCompany(familyId).iconFamilyId)).not.toBeNull();
    }
  });

  it("keeps every documentation link inside the desktop opener scope", () => {
    for (const { docLinks } of Object.values(PROVIDER_FAMILIES)) {
      for (const { url } of docLinks) expect(desktopCapability).toContain(`"url": "${url}"`);
    }
  });

  it("links each kind of user file only where the provider documents it", () => {
    expect(providerDocLink("claude", "instructions")).toBe("https://code.claude.com/docs/en/memory");
    expect(providerDocLink("claude", "settings")).toBe("https://code.claude.com/docs/en/settings");
    expect(providerDocLink("acp", "instructions")).toBeNull();
  });

  it("gives a new configuration its own copy of the family defaults", () => {
    const first = defaultProviderConfiguration("opencode");
    expect(first).toEqual({ schemaVersion: 1, value: { mode: "local" } });
    expect(first.value).not.toBe(defaultProviderConfiguration("opencode").value);
  });

  it("has nothing to add for a family of another build", () => {
    expect(providerDocLink("constructor", "settings")).toBeNull();
    expect(defaultProviderConfiguration("future")).toEqual({ schemaVersion: 1, value: {} });
    expect(providerIcon("toString")).toBeNull();
  });
});
