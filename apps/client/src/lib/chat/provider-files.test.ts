import { describe, expect, it, vi } from "vitest";
import { PROVIDER_FILE_NOTE_KINDS, type ProviderFileRead } from "./contracts";
import {
  PROVIDER_FILE_NOTE_LINKS,
  PROVIDER_FILE_NOTE_NAMES,
  providerFileSaves,
  splitProviderFiles,
} from "./provider-files";

// Load test-only Node APIs without introducing Node globals into the browser type environment.
const { readFileSync } = await vi.importActual<{
  readFileSync: (path: string, encoding: "utf8") => string;
}>("node:fs");
const { fileURLToPath, URL: NodeUrl } = await vi.importActual<{
  URL: typeof URL;
  fileURLToPath: (url: string) => string;
}>("node:url");
const desktopCapability = readFileSync(
  fileURLToPath(new NodeUrl("../../../src-tauri/capabilities/desktop.json", import.meta.url).href),
  "utf8",
);

function file(fileId: string, kind: ProviderFileRead["kind"]): ProviderFileRead {
  return {
    fileId,
    name: fileId,
    kind,
    format: kind === "instructions" ? "markdown" : "json",
    path: `/home/user/${fileId}`,
    exists: true,
    contents: "",
    revision: "r",
  };
}

describe("provider files", () => {
  it("groups instruction and configuration files in backend order", () => {
    const groups = splitProviderFiles([
      file("configuration", "configuration"),
      file("instructions", "instructions"),
      file("global_configuration", "configuration"),
    ]);
    expect(groups.instructions.map((entry) => entry.fileId)).toEqual(["instructions"]);
    expect(groups.configuration.map((entry) => entry.fileId)).toEqual(["configuration", "global_configuration"]);
  });
});

describe("provider file notes", () => {
  it("names and links every note kind the backend reports", () => {
    for (const kind of PROVIDER_FILE_NOTE_KINDS) {
      expect(PROVIDER_FILE_NOTE_NAMES[kind]).toBeTruthy();
      expect(PROVIDER_FILE_NOTE_LINKS[kind]).toMatch(/^https:\/\//);
    }
    const names = Object.values(PROVIDER_FILE_NOTE_NAMES);
    expect(new Set(names).size).toBe(names.length);
  });

  it("keeps every documentation link inside the desktop opener scope", () => {
    for (const url of Object.values(PROVIDER_FILE_NOTE_LINKS)) {
      expect(desktopCapability).toContain(`"url": "${url}"`);
    }
  });
});

describe("provider file saves", () => {
  const instructions: ProviderFileRead = { ...file("instructions", "instructions"), contents: "Be brief", revision: "instructions-revision" };
  const configuration: ProviderFileRead = { ...file("configuration", "configuration"), contents: "{}", revision: "configuration-revision" };

  it("writes nothing while every draft matches the saved files", () => {
    expect(providerFileSaves([instructions, configuration], {})).toEqual([]);
    expect(providerFileSaves([instructions, configuration], { instructions: "Be brief" })).toEqual([]);
  });

  it("saves each edited file against its own revision in file order", () => {
    expect(providerFileSaves([instructions, configuration], { configuration: "", instructions: "Be thorough" })).toEqual([
      { fileId: "instructions", contents: "Be thorough", expectedRevision: "instructions-revision" },
      { fileId: "configuration", contents: "", expectedRevision: "configuration-revision" },
    ]);
  });

  it("ignores drafts for files the provider no longer has", () => {
    expect(providerFileSaves([configuration], { removed: "text" })).toEqual([]);
  });
});
