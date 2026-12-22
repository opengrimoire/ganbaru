import type {
  ProviderFileNoteKind,
  ProviderFileRead,
  ProviderFileSave,
} from "./contracts";

/** Catalog names of the notes about instruction sources the shown files do not cover. */
export const PROVIDER_FILE_NOTE_NAMES = {
  grok_private_home: "grokPrivateHome",
  grok_rules: "grokRules",
  grok_other_home_instructions: "grokOtherHomeInstructions",
  codex_override: "codexOverride",
  opencode_claude_fallback: "opencodeClaudeFallback",
  opencode_instructions: "opencodeInstructions",
  claude_rules: "claudeRules",
} as const satisfies Record<ProviderFileNoteKind, string>;

const GROK_RULES_DOCS = "https://docs.grok.com/build/features/project-rules";
const OPENCODE_RULES_DOCS = "https://opencode.ai/docs/rules/";

/**
 * Official documentation of where each noted instruction source lives. Every URL must also be
 * listed in the desktop opener scope.
 */
export const PROVIDER_FILE_NOTE_LINKS: Readonly<Record<ProviderFileNoteKind, string>> = {
  grok_private_home: GROK_RULES_DOCS,
  grok_rules: GROK_RULES_DOCS,
  grok_other_home_instructions: GROK_RULES_DOCS,
  codex_override: "https://learn.chatgpt.com/docs/agent-configuration/agents-md",
  opencode_claude_fallback: OPENCODE_RULES_DOCS,
  opencode_instructions: OPENCODE_RULES_DOCS,
  claude_rules: "https://code.claude.com/docs/en/memory",
};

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
