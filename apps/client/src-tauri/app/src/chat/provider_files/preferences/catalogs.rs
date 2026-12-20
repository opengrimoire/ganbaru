//! Preferences the Agent files page edits in the configuration files of providers whose
//! agents read that configuration themselves.
//!
//! Codex, Google, Grok, GitHub, OpenCode, Kiro, Meta, and Pi agents load the user's file
//! natively, so these catalogs only make common entries editable without raw TOML or JSON. Like
//! the Claude allowlist, they hold entries that shape answers, limits, history, sharing, or what the CLI
//! reports, and leave out models and effort, which Ganbaru picks per agent, and approvals,
//! sandboxes, permissions, tools, servers, providers, hooks, and credentials.

use ganbaru_chat_providers::agent_preferences::{
    AgentPreference, PreferenceType, agent_preferences, setting,
};

use super::{DocumentSyntax, PreferenceCatalog};
use crate::chat::provider_files::ProviderFileFormat;

/// Codex `config.toml` entries, as the Codex configuration reference documents them.
const CODEX_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["model_reasoning_summary"],
        PreferenceType::Choice(&["auto", "concise", "detailed", "none"]),
    ),
    setting(
        &["model_verbosity"],
        PreferenceType::Choice(&["low", "medium", "high"]),
    ),
    setting(
        &["web_search"],
        PreferenceType::Choice(&["disabled", "cached", "indexed", "live"]),
    ),
    setting(
        &["history", "persistence"],
        PreferenceType::Choice(&["save-all", "none"]),
    ),
    setting(&["hide_agent_reasoning"], PreferenceType::Boolean),
    setting(&["show_raw_agent_reasoning"], PreferenceType::Boolean),
    setting(&["check_for_update_on_startup"], PreferenceType::Boolean),
    setting(&["analytics", "enabled"], PreferenceType::Boolean),
    setting(&["feedback", "enabled"], PreferenceType::Boolean),
    setting(&["model_context_window"], PreferenceType::Count),
    setting(&["model_auto_compact_token_limit"], PreferenceType::Count),
    setting(&["tool_output_token_limit"], PreferenceType::Count),
    setting(&["project_doc_max_bytes"], PreferenceType::Count),
];

/// Antigravity CLI `settings.json` entries, as its settings schema documents them.
const GOOGLE_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["verbosity"],
        PreferenceType::Choice(&["low", "medium", "high"]),
    ),
    setting(&["showThinking"], PreferenceType::Boolean),
    setting(&["showFeedbackSurvey"], PreferenceType::Boolean),
];

/// Grok `config.toml` entries, as the Grok settings reference documents them.
const GROK_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["session", "auto_compact_threshold_percent"],
        PreferenceType::Percentage,
    ),
    setting(&["toolset", "bash", "timeout_secs"], PreferenceType::Count),
    setting(
        &["toolset", "bash", "max_timeout_secs"],
        PreferenceType::Count,
    ),
    setting(
        &["toolset", "bash", "output_byte_limit"],
        PreferenceType::Count,
    ),
    setting(&["tools", "respect_gitignore"], PreferenceType::Boolean),
    setting(&["features", "web_fetch"], PreferenceType::Boolean),
    setting(&["subagents", "enabled"], PreferenceType::Boolean),
    setting(&["memory", "enabled"], PreferenceType::Boolean),
    setting(&["cli", "auto_update"], PreferenceType::Boolean),
    setting(&["ui", "show_thinking_blocks"], PreferenceType::Boolean),
];

/// Copilot CLI `settings.json` entries, as its configuration directory reference documents them.
const GITHUB_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["reasoningSummary"],
        PreferenceType::Choice(&["auto", "concise", "detailed", "none"]),
    ),
    setting(&["showReasoning"], PreferenceType::Boolean),
    setting(&["respectGitignore"], PreferenceType::Boolean),
    setting(&["includeCoAuthoredBy"], PreferenceType::Boolean),
    setting(&["autoUpdate"], PreferenceType::Boolean),
];

/// Kiro `cli.json` entries, as `kiro-cli settings list` describes them. The CLI keeps each dotted
/// name as one flat key.
const KIRO_PREFERENCES: &[AgentPreference] = &[
    setting(&["chat.disableAutoCompaction"], PreferenceType::Boolean),
    setting(
        &["compaction.autoCompactionThreshold"],
        PreferenceType::Percentage,
    ),
    setting(&["cleanup.periodDays"], PreferenceType::Count),
    setting(&["telemetry.enabled"], PreferenceType::Boolean),
    setting(&["app.disableAutoupdates"], PreferenceType::Boolean),
];

/// Meta `settings.json` entries, as its configuration guide documents them.
const META_PREFERENCES: &[AgentPreference] = &[
    setting(&["session_retention_days"], PreferenceType::Count),
    setting(&["contributor_mode_enabled"], PreferenceType::Boolean),
    setting(&["telemetry", "enabled"], PreferenceType::Boolean),
    setting(&["tui", "feedback_enabled"], PreferenceType::Boolean),
];

/// The start of a new Meta settings file. The CLI rejects a file without a schema version. Without
/// a file its sessions keep Contributor mode off, and a file that does not name it can turn it on.
const META_BLANK_DOCUMENT: &str = r#"{"schema_version":1,"contributor_mode_enabled":false}"#;

/// Pi `settings.json` entries, as its settings reference documents them.
const PI_PREFERENCES: &[AgentPreference] = &[
    setting(&["compaction", "enabled"], PreferenceType::Boolean),
    setting(&["compaction", "reserveTokens"], PreferenceType::Count),
    setting(&["compaction", "keepRecentTokens"], PreferenceType::Count),
    setting(
        &["cacheWarming"],
        PreferenceType::Choice(&["off", "streaming", "idle"]),
    ),
    setting(&["images", "autoResize"], PreferenceType::Boolean),
    setting(&["images", "blockImages"], PreferenceType::Boolean),
    setting(&["retry", "enabled"], PreferenceType::Boolean),
    setting(&["retry", "maxRetries"], PreferenceType::Count),
];

/// OpenCode `opencode.json` and `opencode.jsonc` entries, as the OpenCode configuration schema
/// documents them.
const OPENCODE_PREFERENCES: &[AgentPreference] = &[
    setting(
        &["share"],
        PreferenceType::Choice(&["manual", "auto", "disabled"]),
    ),
    setting(
        &["update"],
        PreferenceType::Choice(&["disable", "notify", "auto"]),
    ),
    setting(&["snapshots"], PreferenceType::Boolean),
    setting(&["compaction", "auto"], PreferenceType::Boolean),
    setting(&["compaction", "keep", "tokens"], PreferenceType::Count),
    setting(&["tool_output", "max_lines"], PreferenceType::Count),
    setting(&["tool_output", "max_bytes"], PreferenceType::Count),
];

/// The preferences a provider family's configuration file in `format` offers, and how its text
/// is edited, or `None` when the page edits none.
pub(in crate::chat::provider_files) fn file_preferences(
    family_id: &str,
    format: ProviderFileFormat,
) -> Option<PreferenceCatalog> {
    let (syntax, preferences) = match (family_id, format) {
        ("claude", ProviderFileFormat::Json) => {
            (DocumentSyntax::Json, agent_preferences(family_id))
        }
        ("codex", ProviderFileFormat::Toml) => (DocumentSyntax::Toml, CODEX_PREFERENCES),
        ("google", ProviderFileFormat::Json) => (DocumentSyntax::Json, GOOGLE_PREFERENCES),
        ("grok", ProviderFileFormat::Toml) => (DocumentSyntax::Toml, GROK_PREFERENCES),
        ("github", ProviderFileFormat::Jsonc) => (DocumentSyntax::Jsonc, GITHUB_PREFERENCES),
        ("kiro", ProviderFileFormat::Json) => (DocumentSyntax::Json, KIRO_PREFERENCES),
        ("meta", ProviderFileFormat::Json) => (DocumentSyntax::Json, META_PREFERENCES),
        ("pi", ProviderFileFormat::Json) => (DocumentSyntax::Json, PI_PREFERENCES),
        // OpenCode reads both files as JSON with comments.
        ("opencode", ProviderFileFormat::Json | ProviderFileFormat::Jsonc) => {
            (DocumentSyntax::Jsonc, OPENCODE_PREFERENCES)
        }
        _ => return None,
    };
    (!preferences.is_empty()).then_some(PreferenceCatalog {
        syntax,
        preferences,
        blank_document: if family_id == "meta" {
            META_BLANK_DOCUMENT
        } else {
            ""
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_settings() {
        for catalog in [
            CODEX_PREFERENCES,
            GOOGLE_PREFERENCES,
            GROK_PREFERENCES,
            GITHUB_PREFERENCES,
            OPENCODE_PREFERENCES,
            KIRO_PREFERENCES,
            META_PREFERENCES,
            PI_PREFERENCES,
        ] {
            let mut ids = catalog.iter().map(AgentPreference::id).collect::<Vec<_>>();
            let count = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), count);
            assert!(catalog.iter().all(|preference| matches!(
                preference.location,
                ganbaru_chat_providers::agent_preferences::PreferenceLocation::Setting(_)
            )));
        }
    }

    #[test]
    fn each_family_edits_only_the_file_format_its_cli_reads() {
        let syntax =
            |family, format| file_preferences(family, format).map(|catalog| catalog.syntax);
        assert_eq!(
            syntax("claude", ProviderFileFormat::Json),
            Some(DocumentSyntax::Json)
        );
        assert_eq!(
            syntax("codex", ProviderFileFormat::Toml),
            Some(DocumentSyntax::Toml)
        );
        assert_eq!(
            syntax("google", ProviderFileFormat::Json),
            Some(DocumentSyntax::Json)
        );
        assert_eq!(
            syntax("grok", ProviderFileFormat::Toml),
            Some(DocumentSyntax::Toml)
        );
        assert_eq!(
            syntax("github", ProviderFileFormat::Jsonc),
            Some(DocumentSyntax::Jsonc)
        );
        assert_eq!(
            syntax("kiro", ProviderFileFormat::Json),
            Some(DocumentSyntax::Json)
        );
        assert_eq!(
            syntax("opencode", ProviderFileFormat::Json),
            Some(DocumentSyntax::Jsonc)
        );
        assert_eq!(
            syntax("opencode", ProviderFileFormat::Jsonc),
            Some(DocumentSyntax::Jsonc)
        );
        assert_eq!(syntax("codex", ProviderFileFormat::Markdown), None);
        assert_eq!(syntax("claude", ProviderFileFormat::Markdown), None);
        assert_eq!(syntax("acp", ProviderFileFormat::Json), None);
    }
}
