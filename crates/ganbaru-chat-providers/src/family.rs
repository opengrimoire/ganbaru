//! What Ganbaru knows about each provider family outside its sessions, as one record.
//!
//! The registry, the setup steps, the update checks, the changelog links, the default homes, and
//! the runtime review all read a family's [`ProviderFamily`], so a new family fills in one record
//! and every surface has it.

use crate::ProviderDriver;
use crate::account_use::AccountRule;
use crate::agent_preferences::agent_preferences;
use crate::cli_changelog::Changelog;
use crate::cli_install::Installer;
use crate::cli_updates::CliUpdates;
use crate::home_identity::DefaultHome;
use crate::models::*;
use crate::registry::{ProviderCompatibilityRange, admit_version};
use crate::runtime_review::RuntimeAllowlist;
use ganbaru_chat_contracts::model_recommendation::NativeCompany;

const DESKTOP_PLATFORMS: [&str; 3] = ["linux", "windows", "macos"];

/// The facts of one provider family and the driver that runs it.
pub(crate) struct ProviderFamily {
    pub id: &'static str,
    pub display_name: &'static str,
    /// The company whose models this family runs natively, which its recommended model prefers.
    pub native_company: NativeCompany,
    pub protocol_name: &'static str,
    pub maturity: ProviderMaturity,
    /// Command names tried in order; empty when the person names the program.
    pub executable_candidates: &'static [&'static str],
    /// Other names the vendor installs the same program under, which an unrelated or outdated
    /// program may also use. Discovery takes one only when its probe succeeds.
    pub executable_aliases: &'static [&'static str],
    /// The supported versions; `None` for a program with no known version scheme.
    pub versions: Option<SupportedVersions>,
    /// What sessions of this family can offer.
    pub capabilities: fn() -> Vec<ProviderCapability>,
    /// The vendor's documented setup; `None` when the person names the program.
    pub installer: Option<Installer>,
    /// The CLI's own updater; `None` when the person names the program.
    pub updates: Option<CliUpdates>,
    /// The release notes; `None` when the vendor publishes none for the CLI.
    pub changelog: Option<Changelog>,
    /// Where the CLI keeps its sign-in; `None` when Ganbaru knows of no such folder.
    pub default_home: Option<DefaultHome>,
    /// Portable runtime values that apply without a confirmation on this device.
    pub runtime_allowlist: RuntimeAllowlist,
    /// Whether discovery configures an installed CLI by itself. A `false` family is shown as
    /// installed, and the person sets it up.
    pub automatic_setup: bool,
    /// Whether work may start while the person does not prompt it: from a scheduled message or a
    /// delegation. A family is `false` when its vendor's terms do not clearly allow that.
    pub unattended_starts: bool,
    /// How a configuration shows that it runs on an API key that may serve other people.
    pub account_rule: AccountRule,
    /// The ids under which the public ACP registry lists agents of this family, which the picker
    /// of other ACP agents leads here.
    pub acp_registry_ids: &'static [&'static str],
    pub create_driver: fn(ProviderInstanceConfig) -> ChatResult<Box<dyn ProviderDriver>>,
}

/// A supported version range with the parser that reads it.
pub(crate) struct SupportedVersions {
    pub range: ProviderCompatibilityRange,
    pub admit: fn(&ProviderCompatibilityRange, &str) -> ChatResult<ProviderVersionAdmission>,
}

impl SupportedVersions {
    /// The range `range`, read with the provider's parser `V`.
    pub const fn new<V: crate::registry::VersionOrder>(range: ProviderCompatibilityRange) -> Self {
        Self {
            range,
            admit: admit_version::<V>,
        }
    }
}

impl ProviderFamily {
    /// The description of this family that the interface reads.
    pub fn metadata(&self) -> ProviderFamilyMetadataRead {
        let range = self.compatibility();
        ProviderFamilyMetadataRead {
            family_id: ProviderFamilyId::new(self.id)
                .expect("static provider family ID must be valid"),
            display_name: self.display_name.to_string(),
            configuration_schema_version: 1,
            supported_platforms: DESKTOP_PLATFORMS.map(str::to_string).to_vec(),
            minimum_tested_cli_version: range.map(|range| range.minimum.to_string()),
            maximum_tested_cli_version: range.map(|range| range.maximum_tested.to_string()),
            update_command: self
                .updates
                .as_ref()
                .map(|updates| updates.command.to_string()),
            install_guide: self
                .installer
                .as_ref()
                .map(|installer| installer.guide(cfg!(windows))),
            default_executable_candidates: self
                .executable_candidates
                .iter()
                .map(|candidate| (*candidate).to_string())
                .collect(),
            home: self.default_home.map(|home| ProviderHomeSetting {
                variable: home.variable.to_string(),
                reserved: home.reserved,
            }),
            filters_preferences: !agent_preferences(self.id).is_empty(),
            automatic_setup: self.automatic_setup,
            implementation_status: ProviderImplementationStatus::Available,
            maturity: self.maturity,
            protocol_name: self.protocol_name.to_string(),
            potential_capabilities: (self.capabilities)(),
            unavailable_reason: None,
        }
    }

    pub fn compatibility(&self) -> Option<&ProviderCompatibilityRange> {
        self.versions.as_ref().map(|versions| &versions.range)
    }
}

/// Every family this build runs, in the order the interface lists them.
pub(crate) static PROVIDER_FAMILIES: [&ProviderFamily; 10] = [
    &crate::codex::CODEX_FAMILY,
    &crate::claude::CLAUDE_FAMILY,
    &crate::acp::GOOGLE_PROFILE.family,
    &crate::acp::GROK_PROFILE.family,
    &crate::acp::GITHUB_PROFILE.family,
    &crate::opencode::OPENCODE_FAMILY,
    &crate::acp::KIRO_PROFILE.family,
    &crate::acp::META_PROFILE.family,
    &crate::pi::PI_FAMILY,
    &crate::acp::GENERIC_PROFILE.family,
];

/// The record of `family_id`; `None` for a family this build does not run.
pub(crate) fn provider_family(family_id: &str) -> Option<&'static ProviderFamily> {
    PROVIDER_FAMILIES
        .into_iter()
        .find(|family| family.id == family_id)
}

/// The other names the program of `family_id` is installed under, which count only when the
/// program found there passes the family's probe.
pub fn executable_aliases(family_id: &str) -> &'static [&'static str] {
    provider_family(family_id).map_or(&[], |family| family.executable_aliases)
}

/// Whether a scheduled message or a delegation may start work of `family_id`. A family this build
/// does not know may not.
pub fn allows_unattended_starts(family_id: &str) -> bool {
    provider_family(family_id).is_some_and(|family| family.unattended_starts)
}

/// The family that runs the agent the public ACP registry lists as `agent_id`, when it has one.
pub(crate) fn family_of_registry_agent(agent_id: &str) -> Option<&'static str> {
    PROVIDER_FAMILIES
        .into_iter()
        .find(|family| family.acp_registry_ids.contains(&agent_id))
        .map(|family| family.id)
}

#[cfg(test)]
mod tests;
