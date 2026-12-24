import type { ProviderFileRead, ProviderFileSave } from "./contracts";

/** Instruction files first, then configuration files, each in backend order. */
export function splitProviderFiles(files: readonly ProviderFileRead[]): {
  instructions: ProviderFileRead[];
  configuration: ProviderFileRead[];
} {
  return {
    instructions: files.filter((file) => file.kind === "instructions"),
    configuration: files.filter((file) => file.kind === "configuration"),
  };
}

/**
 * The saves that write every edited file of a provider, in file order: one per file whose draft
 * differs from its saved text.
 *
 * @param files Saved files of the provider.
 * @param textDrafts Edited text, keyed by file ID.
 */
export function providerFileSaves(
  files: readonly ProviderFileRead[],
  textDrafts: Readonly<Record<string, string>>,
): ProviderFileSave[] {
  return files.flatMap((file): ProviderFileSave[] => {
    const draft = textDrafts[file.fileId];
    if (draft === undefined || draft === file.contents) return [];
    return [{ fileId: file.fileId, contents: draft, expectedRevision: file.revision }];
  });
}
