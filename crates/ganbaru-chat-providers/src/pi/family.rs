//! The Pi family record: setup, updates, and what applies without a confirmation.

use super::PiProviderDriver;
use super::cli::{PI_COMPATIBILITY, PI_HOME_VARIABLE};
use super::support::capability_kinds;
use crate::ProviderDriver;
use crate::account_use::{AccountRule, ModelVendorKey};
use crate::cli_changelog::Changelog;
use crate::cli_install::{Installer, WindowsRoot};
use crate::cli_updates::{CliUpdates, ReleaseSource, VersionPin};
use crate::family::{ProviderFamily, SupportedVersions};
use crate::home_identity::DefaultHome;
use crate::models::*;
use crate::registry::CoreVersion;
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;
use ganbaru_chat_contracts::provider_names::PI_DISPLAY_NAME;

/// Pi with the models, the sign-ins, and the extensions of the person's own install.
pub static PI_FAMILY: ProviderFamily = ProviderFamily {
    id: "pi",
    display_name: PI_DISPLAY_NAME,
    native_company: NativeCompany::None,
    protocol_name: "pi-rpc",
    maturity: ProviderMaturity::Beta,
    executable_candidates: &["pi"],
    executable_aliases: &[],
    versions: Some(SupportedVersions::new::<CoreVersion>(PI_COMPATIBILITY)),
    capabilities: capability_kinds,
    installer: Some(Installer {
        unix: "curl -fsSL https://pi.dev/install.sh | sh",
        windows: "irm https://pi.dev/install.ps1 | iex",
        // Pi signs in through its `/login` command.
        sign_in: "pi",
        unix_sign_in_after_install: "pi",
        // `pi.cmd` skips the `.ps1` launcher that the default PowerShell execution policy refuses
        // to run.
        windows_sign_in_after_install: "pi.cmd",
        docs_url: "https://docs.pi.dev/latest/quickstart",
        windows_requirement: None,
        unix_directories: &[&[".local", "bin"], &[".pi", "agent", "bin"]],
        windows_directories: &[(WindowsRoot::Home, &[".pi", "agent", "bin"])],
    }),
    updates: Some(CliUpdates {
        command: "pi update self",
        pin: VersionPin::None,
        older_line: None,
        releases: Some(ReleaseSource::Npm("@earendil-works/pi-coding-agent")),
    }),
    changelog: Some(Changelog::PerRelease {
        prefix: "https://github.com/earendil-works/pi/releases/tag/v",
    }),
    default_home: Some(DefaultHome {
        variable: PI_HOME_VARIABLE,
        reserved: true,
        folder: &[".pi", "agent"],
    }),
    automatic_setup: false,
    unattended_starts: true,
    account_rule: AccountRule::ModelVendor {
        vendors: &[
            ModelVendorKey {
                provider: "anthropic",
                variables: &["ANTHROPIC_API_KEY"],
            },
            ModelVendorKey {
                provider: "google",
                variables: &["GEMINI_API_KEY"],
            },
            ModelVendorKey {
                provider: "meta",
                variables: &["META_API_KEY"],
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
        overrides: &["ANTHROPIC_OAUTH_TOKEN"],
    },
    acp_registry_ids: &["pi-acp"],
    runtime_allowlist: RuntimeAllowlist {
        silent_inherited: &[
            "ANTHROPIC_API_KEY",
            "DEEPSEEK_API_KEY",
            "GEMINI_API_KEY",
            "GROQ_API_KEY",
            "META_API_KEY",
            "MISTRAL_API_KEY",
            "OPENAI_API_KEY",
            "OPENROUTER_API_KEY",
            "XAI_API_KEY",
        ],
        flags: &["--verbose"],
        valued_options: &["--model", "--models", "--provider", "--thinking"],
        ..RuntimeAllowlist::EMPTY
    },
    create_driver: |configuration| {
        PiProviderDriver::new(configuration)
            .map(|driver| Box::new(driver) as Box<dyn ProviderDriver>)
    },
};
