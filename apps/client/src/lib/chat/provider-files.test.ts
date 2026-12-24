import { describe, expect, it } from "vitest";
import type { ProviderFileRead } from "./contracts";
import { providerFileSaves, splitProviderFiles } from "./provider-files";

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
