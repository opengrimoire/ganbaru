//! The Codex family record: setup, updates, and what applies without a confirmation.

use super::CodexProviderDriver;
use super::protocol::CODEX_COMPATIBILITY;
use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::models::*;
use crate::registry::CoreVersion;
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::CODEX_DISPLAY_NAME;

pub static CODEX_FAMILY: ProviderFamily = ProviderFamily {
    id: "codex",
    display_name: CODEX_DISPLAY_NAME,
    native_company: NativeCompany::OpenAi,
    protocol_name: "codex-app-server",
    maturity: ProviderMaturity::Stable,
    executable_candidates: &["codex"],
    executable_aliases: &[],
    versions: Some(SupportedVersions::new::<CoreVersion>(CODEX_COMPATIBILITY)),
    capabilities: codex_capability_kinds,
    installer: Some(Installer {
        unix: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        windows: "irm https://chatgpt.com/codex/install.ps1 | iex",
        sign_in: "codex login",
        unix_sign_in_after_install: "codex login",
        windows_sign_in_after_install: "codex login",
        docs_url: "https://developers.openai.com/codex/cli",
        windows_requirement: None,
        unix_directories: &[&[".local", "bin"]],
        windows_directories: &[(
            WindowsRoot::LocalAppData,
            &["Programs", "OpenAI", "Codex", "bin"],
        )],
    }),
    updates: Some(CliUpdates {
        command: "codex update",
        pin: VersionPin::None,
        older_line: None,
        releases: Some(ReleaseSource::Npm("@openai%2Fcodex")),
    }),
    // Each release has its notes on its GitHub release, tagged `rust-v<version>`.
    changelog: Some(Changelog::PerRelease {
        prefix: "https://github.com/openai/codex/releases/tag/rust-v",
    }),
    default_home: Some(DefaultHome {
        variable: "CODEX_HOME",
        reserved: true,
        folder: &[".codex"],
    }),
    automatic_setup: true,
    unattended_starts: true,
    account_rule: AccountRule::ReportedAccount,
    acp_registry_ids: &["codex-acp"],
    runtime_allowlist: RuntimeAllowlist {
        silent_inherited: &["CODEX_API_KEY", "OPENAI_API_KEY"],
        flags: &["--strict-config"],
        codex_config_keys: &[
            "hide_agent_reasoning",
            "model_reasoning_summary",
            "model_verbosity",
            "show_raw_agent_reasoning",
        ],
        ..RuntimeAllowlist::EMPTY
    },
    create_driver: |configuration| {
        CodexProviderDriver::new(configuration)
            .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
    },
};

pub(super) fn codex_capability_kinds() -> Vec<ProviderCapability> {
    vec![
        ProviderCapability::NativeResume,
        ProviderCapability::NativeRollback,
        ProviderCapability::NativePlan,
        ProviderCapability::Steering,
        ProviderCapability::DynamicModelChange,
        ProviderCapability::Images,
        ProviderCapability::FileReferences,
        ProviderCapability::Skills,
        ProviderCapability::SlashCommands,
        ProviderCapability::Approvals,
        ProviderCapability::StructuredQuestions,
        ProviderCapability::ReasoningSummaries,
        ProviderCapability::StructuredPlans,
        ProviderCapability::ContextUsage,
        ProviderCapability::McpStatus,
        ProviderCapability::AccountStatus,
        ProviderCapability::RateLimitStatus,
        ProviderCapability::ProviderDiffs,
        ProviderCapability::TaskActivity,
    ]
}
