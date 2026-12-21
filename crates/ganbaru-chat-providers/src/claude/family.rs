//! The Claude Code family record: setup, updates, and what applies without a confirmation.

use super::ClaudeProviderDriver;
use super::protocol::{API_KEY_VARIABLE, CLAUDE_COMPATIBILITY, ClaudeVersion};
use super::support::claude_capability_kinds;
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::models::*;
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::CLAUDE_DISPLAY_NAME;

pub static CLAUDE_FAMILY: ProviderFamily = ProviderFamily {
    id: "claude",
    display_name: CLAUDE_DISPLAY_NAME,
    native_company: NativeCompany::Anthropic,
    protocol_name: "claude-stream-json",
    maturity: ProviderMaturity::Stable,
    executable_candidates: &["claude"],
    executable_aliases: &[],
    versions: Some(SupportedVersions::new::<ClaudeVersion>(
        CLAUDE_COMPATIBILITY,
    )),
    capabilities: claude_capability_kinds,
    installer: Some(Installer {
        unix: "curl -fsSL https://claude.ai/install.sh | bash",
        windows: "irm https://claude.ai/install.ps1 | iex",
        sign_in: "claude auth login",
        // The installer leaves its folder off `PATH` on every platform and only prints how to add it.
        unix_sign_in_after_install: "~/.local/bin/claude auth login",
        windows_sign_in_after_install: r#"& "$HOME\.local\bin\claude.exe" auth login"#,
        docs_url: "https://code.claude.com/docs/en/setup",
        windows_requirement: None,
        unix_directories: &[&[".local", "bin"]],
        windows_directories: &[(WindowsRoot::Home, &[".local", "bin"])],
    }),
    updates: Some(CliUpdates {
        command: "claude update",
        pin: VersionPin::None,
        older_line: None,
        releases: Some(ReleaseSource::ClaudeChannel),
    }),
    // The headings of the page carry ids such as `2-1-337`.
    changelog: Some(Changelog::DashedAnchor {
        page: "https://code.claude.com/docs/en/changelog",
    }),
    default_home: Some(DefaultHome {
        variable: "CLAUDE_CONFIG_DIR",
        reserved: true,
        folder: &[".claude"],
    }),
    automatic_setup: true,
    unattended_starts: true,
    account_rule: AccountRule::ConfiguredKey {
        keys: &[&[API_KEY_VARIABLE]],
        overrides: &[
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_FOUNDRY",
            "CLAUDE_CODE_USE_VERTEX",
        ],
    },
    acp_registry_ids: &["claude-acp"],
    runtime_allowlist: RuntimeAllowlist {
        silent_environment: &[
            "API_TIMEOUT_MS",
            "BASH_DEFAULT_TIMEOUT_MS",
            "BASH_MAX_OUTPUT_LENGTH",
            "BASH_MAX_TIMEOUT_MS",
            "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE",
            "CLAUDE_CODE_DISABLE_1M_CONTEXT",
            "CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING",
            "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "CLAUDE_CODE_DISABLE_THINKING",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
            "DISABLE_AUTOUPDATER",
            "DISABLE_ERROR_REPORTING",
            "DISABLE_TELEMETRY",
            "MAX_THINKING_TOKENS",
            "MCP_TIMEOUT",
            "MCP_TOOL_TIMEOUT",
        ],
        silent_inherited: &[API_KEY_VARIABLE, "CLAUDE_CODE_OAUTH_TOKEN"],
        valued_options: &["--fallback-model"],
        ..RuntimeAllowlist::EMPTY
    },
    create_driver: |configuration| {
        ClaudeProviderDriver::new(configuration)
            .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
    },
};
