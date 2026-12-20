import type {
  ProviderFileNoteKind,
  ProviderFileRead,
  ProviderFileSave,
  ProviderPreferenceEdit,
  ProviderPreferenceRead,
} from "./contracts";

/** Catalog names of the agent preferences Settings describes, keyed by preference ID. */
export const PROVIDER_PREFERENCE_NAMES = {
  language: "language",
  alwaysThinkingEnabled: "alwaysThinking",
  showThinkingSummaries: "thinkingSummaries",
  "attribution.commit": "commitAttribution",
  "attribution.pr": "pullRequestAttribution",
  CLAUDE_CODE_DISABLE_1M_CONTEXT: "disableLongContext",
  CLAUDE_CODE_DISABLE_THINKING: "disableThinking",
  CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING: "disableAdaptiveThinking",
  CLAUDE_CODE_MAX_OUTPUT_TOKENS: "maxOutputTokens",
  MAX_THINKING_TOKENS: "maxThinkingTokens",
  CLAUDE_AUTOCOMPACT_PCT_OVERRIDE: "autoCompactPercentage",
  API_TIMEOUT_MS: "apiTimeout",
  BASH_DEFAULT_TIMEOUT_MS: "commandTimeout",
  BASH_MAX_TIMEOUT_MS: "commandMaxTimeout",
  BASH_MAX_OUTPUT_LENGTH: "commandOutputLength",
  DISABLE_TELEMETRY: "disableTelemetry",
  DISABLE_ERROR_REPORTING: "disableErrorReporting",
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "disableNonessentialTraffic",
  CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY: "disableFeedbackSurvey",
  model_reasoning_summary: "codexReasoningSummary",
  model_verbosity: "codexVerbosity",
  web_search: "codexWebSearch",
  "history.persistence": "codexHistory",
  hide_agent_reasoning: "codexHideReasoning",
  show_raw_agent_reasoning: "codexRawReasoning",
  check_for_update_on_startup: "codexUpdateCheck",
  "analytics.enabled": "codexAnalytics",
  "feedback.enabled": "codexFeedback",
  model_context_window: "codexContextWindow",
  model_auto_compact_token_limit: "codexAutoCompactLimit",
  tool_output_token_limit: "codexToolOutputLimit",
  project_doc_max_bytes: "codexProjectDocBytes",
  verbosity: "googleVerbosity",
  showThinking: "googleThinking",
  showFeedbackSurvey: "googleFeedbackSurvey",
  "session.auto_compact_threshold_percent": "grokAutoCompactPercentage",
  "toolset.bash.timeout_secs": "grokCommandTimeout",
  "toolset.bash.max_timeout_secs": "grokCommandMaxTimeout",
  "toolset.bash.output_byte_limit": "grokCommandOutputLimit",
  "tools.respect_gitignore": "grokRespectGitignore",
  "features.web_fetch": "grokWebFetch",
  "subagents.enabled": "grokSubagents",
  "memory.enabled": "grokMemory",
  "cli.auto_update": "grokAutoUpdate",
  "ui.show_thinking_blocks": "grokThinkingBlocks",
  reasoningSummary: "githubReasoningSummary",
  showReasoning: "githubReasoning",
  respectGitignore: "githubRespectGitignore",
  includeCoAuthoredBy: "githubCoAuthor",
  autoUpdate: "githubAutoUpdate",
  share: "opencodeShare",
  update: "opencodeUpdate",
  snapshots: "opencodeSnapshots",
  "compaction.auto": "opencodeAutoCompact",
  "compaction.keep.tokens": "opencodeCompactionKeepTokens",
  "tool_output.max_lines": "opencodeToolOutputLines",
  "tool_output.max_bytes": "opencodeToolOutputBytes",
  "chat.disableAutoCompaction": "kiroNoAutoCompact",
  "compaction.autoCompactionThreshold": "kiroAutoCompactPercentage",
  "cleanup.periodDays": "kiroCleanupDays",
  "telemetry.enabled": "usageData",
  "app.disableAutoupdates": "kiroNoAutoUpdate",
  session_retention_days: "metaSessionDays",
  contributor_mode_enabled: "metaContributorMode",
  "tui.feedback_enabled": "metaFeedback",
  "compaction.enabled": "piAutoCompact",
  "compaction.reserveTokens": "piCompactionReserve",
  "compaction.keepRecentTokens": "piCompactionKeepTokens",
  cacheWarming: "piCacheWarming",
  "images.autoResize": "piImageResize",
  "images.blockImages": "piNoImages",
  "retry.enabled": "piRetry",
  "retry.maxRetries": "piRetryCount",
} as const;

export type ProviderPreferenceName = (typeof PROVIDER_PREFERENCE_NAMES)[keyof typeof PROVIDER_PREFERENCE_NAMES];

/**
 * The catalog name of a preference, or null for an ID this build has no description for.
 *
 * @param id Dotted settings path or variable name the backend reports.
 */
export function providerPreferenceName(id: string): ProviderPreferenceName | null {
  return isDescribedPreference(id) ? PROVIDER_PREFERENCE_NAMES[id] : null;
}

function isDescribedPreference(id: string): id is keyof typeof PROVIDER_PREFERENCE_NAMES {
  return Object.hasOwn(PROVIDER_PREFERENCE_NAMES, id);
}

/** Catalog names of the values choice preferences offer; values that mean the same share a name. */
export const PROVIDER_PREFERENCE_OPTION_NAMES = {
  auto: "automatic",
  concise: "concise",
  detailed: "detailed",
  none: "none",
  low: "low",
  medium: "medium",
  high: "high",
  off: "off",
  disabled: "off",
  disable: "off",
  cached: "cached",
  indexed: "indexed",
  live: "live",
  "save-all": "saveAll",
  manual: "manual",
  notify: "notify",
  streaming: "duringReplies",
  idle: "betweenReplies",
} as const;

export type ProviderPreferenceOptionName =
  (typeof PROVIDER_PREFERENCE_OPTION_NAMES)[keyof typeof PROVIDER_PREFERENCE_OPTION_NAMES];

/**
 * The catalog name of a choice value, or null for a value this build has no label for.
 *
 * @param value Option the backend reports for a choice preference.
 */
export function providerPreferenceOptionName(value: string): ProviderPreferenceOptionName | null {
  return isDescribedOption(value) ? PROVIDER_PREFERENCE_OPTION_NAMES[value] : null;
}

function isDescribedOption(value: string): value is keyof typeof PROVIDER_PREFERENCE_OPTION_NAMES {
  return Object.hasOwn(PROVIDER_PREFERENCE_OPTION_NAMES, value);
}

/**
 * The value to save for text a user typed into a count, percentage, or text preference.
 *
 * Blank input clears the preference, except that a text preference whose empty value has a
 * meaning keeps an empty string. Counts and percentages are trimmed and left for the backend to
 * check.
 *
 * @param entry Preference being edited.
 * @param input Text from the field.
 */
export function providerPreferenceInputValue(entry: ProviderPreferenceRead, input: string): string | null {
  if (entry.valueType === "text") {
    if (input.length > 0) return input;
    return entry.emptyAllowed ? "" : null;
  }
  const trimmed = input.trim();
  return trimmed.length > 0 ? trimmed : null;
}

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

/** Unsaved preference values of one configuration file, keyed by preference ID. */
export type ProviderPreferenceDrafts = Readonly<Record<string, ProviderPreferenceEdit["value"]>>;

/**
 * The saves that write every pending edit of a provider's files, in file order: one per file
 * whose text draft differs from its saved text or whose preference drafts change a saved value.
 *
 * @param files Saved files of the provider.
 * @param textDrafts Edited text, keyed by file ID.
 * @param preferenceDrafts Unsaved preference values, keyed by file ID.
 */
export function providerFileSaves(
  files: readonly ProviderFileRead[],
  textDrafts: Readonly<Record<string, string>>,
  preferenceDrafts: Readonly<Record<string, ProviderPreferenceDrafts>>,
): ProviderFileSave[] {
  return files.flatMap((file): ProviderFileSave[] => {
    const draft = textDrafts[file.fileId];
    const contents = draft !== undefined && draft !== file.contents ? draft : null;
    const drafts = preferenceDrafts[file.fileId] ?? {};
    const preferences = (file.preferences?.entries ?? [])
      .filter((entry) => Object.hasOwn(drafts, entry.id) && drafts[entry.id] !== entry.value)
      .map((entry): ProviderPreferenceEdit => ({ preferenceId: entry.id, value: drafts[entry.id] ?? null }));
    if (contents === null && preferences.length === 0) return [];
    return [{ fileId: file.fileId, contents, preferences, expectedRevision: file.revision }];
  });
}

/**
 * The deepest folder that holds every file a provider reads, written with the separator the
 * paths use, or `null` when there are no files or they share no folder (different drives).
 */
export function providerFilesFolder(files: readonly Pick<ProviderFileRead, "path">[]): string | null {
  const folders = files.map((file) => file.path.split(/[\\/]/).slice(0, -1));
  const [first, ...rest] = folders;
  if (!first || first.length === 0) return null;
  let length = first.length;
  for (const folder of rest) {
    let shared = 0;
    while (shared < Math.min(length, folder.length) && folder[shared] === first[shared]) shared += 1;
    length = shared;
  }
  if (length === 0) return null;
  const separator = /[\\/]/.exec(files[0]?.path ?? "")?.[0] ?? "/";
  const common = first.slice(0, length);
  return common.length === 1 && common[0] === "" ? separator : common.join(separator);
}
