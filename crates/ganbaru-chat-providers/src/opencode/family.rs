//! The OpenCode family record: setup, updates, and what applies without a confirmation.

use super::OpenCodeProviderDriver;
use super::cli::{OPENCODE_COMPATIBILITY, OpenCodeVersion};
use super::support::capability_kinds;
use crate::ProviderDriver;
use crate::account_use::{AccountRule, ModelVendorKey};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, NODE_JS, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::models::*;
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::OPENCODE_DISPLAY_NAME;

/// OpenCode on its version 1 line: the installer and the package name version 1 rather than the
/// version 2 line Ganbaru has no runtime for.
pub static OPENCODE_FAMILY: ProviderFamily = ProviderFamily {
    id: "opencode",
    display_name: OPENCODE_DISPLAY_NAME,
    native_company: NativeCompany::None,
    protocol_name: "opencode-openapi",
    maturity: ProviderMaturity::Beta,
    executable_candidates: &["opencode"],
    executable_aliases: &[],
    versions: Some(SupportedVersions::new::<OpenCodeVersion>(
        OPENCODE_COMPATIBILITY,
    )),
    capabilities: capability_kinds,
    installer: Some(Installer {
        unix: "curl -fsSL https://opencode.ai/install | bash",
        // OpenCode documents no PowerShell installer; its version 1 npm package installs
        // on Windows wherever Node.js is present.
        // `npm.cmd` and `opencode.cmd` skip the `.ps1` shims that the default PowerShell
        // execution policy refuses to run.
        windows: "npm.cmd install -g opencode-ai@1",
        sign_in: "opencode auth login",
        unix_sign_in_after_install: "opencode auth login",
        windows_sign_in_after_install: "opencode.cmd auth login",
        docs_url: "https://opencode.ai/docs/",
        windows_requirement: Some(&NODE_JS),
        unix_directories: &[&[".opencode", "bin"]],
        windows_directories: &[(WindowsRoot::RoamingAppData, &["npm"])],
    }),
    updates: Some(CliUpdates {
        command: "opencode upgrade",
        pin: VersionPin::Positional,
        older_line: None,
        releases: Some(ReleaseSource::Npm("opencode-ai")),
    }),
    // Each release has its notes on its GitHub release, tagged `v<version>`.
    changelog: Some(Changelog::PerRelease {
        prefix: "https://github.com/anomalyco/opencode/releases/tag/v",
    }),
    default_home: Some(DefaultHome {
        variable: "OPENCODE_CONFIG_DIR",
        reserved: false,
        folder: &[".config", "opencode"],
    }),
    automatic_setup: true,
    unattended_starts: true,
    account_rule: AccountRule::ModelVendor {
        vendors: &[
            ModelVendorKey {
                provider: "anthropic",
                variables: &["ANTHROPIC_API_KEY"],
            },
            ModelVendorKey {
                provider: "google",
                variables: &[
                    "GEMINI_API_KEY",
                    "GOOGLE_API_KEY",
                    "GOOGLE_GENERATIVE_AI_API_KEY",
                ],
            },
            ModelVendorKey {
                provider: "meta",
                variables: &["META_MODEL_API_KEY"],
            },
            ModelVendorKey {
                provider: "openai",
                variables: &["OPENAI_API_KEY"],
            },
            ModelVendorKey {
                provider: "xai",
                variables: &["XAI_API_KEY"],
            },
        ],
        overrides: &["OPENCODE_CONFIG_CONTENT"],
    },
    acp_registry_ids: &["opencode", "opencode-v2"],
    runtime_allowlist: RuntimeAllowlist {
        silent_inherited: &[
            "ANTHROPIC_API_KEY",
            "DEEPSEEK_API_KEY",
            "GEMINI_API_KEY",
            "GOOGLE_GENERATIVE_AI_API_KEY",
            "GROQ_API_KEY",
            "META_MODEL_API_KEY",
            "MISTRAL_API_KEY",
            "OPENAI_API_KEY",
            "OPENROUTER_API_KEY",
            "XAI_API_KEY",
        ],
        flags: &["--print-logs"],
        valued_options: &["--log-level"],
        ..RuntimeAllowlist::EMPTY
    },
    create_driver: |configuration| {
        OpenCodeProviderDriver::new(configuration)
            .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
    },
};
