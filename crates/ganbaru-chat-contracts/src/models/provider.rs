use super::{
    CredentialReferenceId, ModelCatalogSource, ModelId, ProbeState, ProviderCapability,
    ProviderFamilyId, ProviderImplementationStatus, ProviderInstanceId, ProviderMaturity,
    UtcTimestamp, VersionedJson,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Eq, PartialEq)]
pub struct ProviderInternalMcpConfig {
    pub name: String,
    pub url: String,
    pub bearer_token: String,
    /// Enables the provider's fail-closed organizational authority boundary.
    ///
    /// The internal MCP endpoint also serves personal Chat resources, so its
    /// presence alone must never imply an organizational assignment.
    pub organizational_authority: bool,
    /// Provider tool names of the internal tools an organizational run calls without an
    /// approval prompt. Empty for a direct thread, and ignored by providers without a
    /// verified per-tool approval setting.
    pub pre_approved_tools: Vec<String>,
    /// The pre-approved tools that only some runs are offered. An agent that refuses to start
    /// when its tool list names an absent tool leaves them out.
    pub conditional_tools: Vec<String>,
    /// The execution target an organizational run was authorized for, set exactly when
    /// `organizational_authority` is. A driver that enforces scopes fails closed without it.
    pub organizational_scope: Option<ProviderOrganizationalScope>,
}

/// The authorized execution target of one organizational run, as a provider driver enforces it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ProviderOrganizationalScope {
    /// No native workspace: the run works from an application-managed neutral directory.
    Conversation,
    /// One project working folder at the granted capability.
    Folder {
        capability: ProviderFolderCapability,
    },
    /// A writable private scratch directory.
    Scratch,
}

/// The folder capability of an organizational folder target. Unlike
/// `ChatFolderCapability`, it cannot be `None`, because a target folder always carries a grant.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderFolderCapability {
    Read,
    Edit,
    Execute,
    Publish,
}

impl ProviderFolderCapability {
    /// Parses the stored capability of an execution target folder source; `none` and unknown
    /// values have no provider scope.
    pub fn from_storage(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "edit" => Some(Self::Edit),
            "execute" => Some(Self::Execute),
            "publish" => Some(Self::Publish),
            _ => None,
        }
    }
}

impl std::fmt::Debug for ProviderInternalMcpConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProviderInternalMcpConfig")
            .field("name", &self.name)
            .field("url", &self.url)
            .field("bearer_token", &"[REDACTED]")
            .field("organizational_authority", &self.organizational_authority)
            .field("pre_approved_tools", &self.pre_approved_tools)
            .field("organizational_scope", &self.organizational_scope)
            .finish()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstanceConfig {
    pub schema_version: u32,
    pub instance_id: ProviderInstanceId,
    pub family_id: ProviderFamilyId,
    pub label: String,
    pub enabled: bool,
    pub executable: String,
    pub provider_home: Option<String>,
    pub launch_arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub credential_references: BTreeMap<String, CredentialReferenceId>,
    pub provider_config: VersionedJson,
    #[serde(skip)]
    pub internal_mcp: Option<ProviderInternalMcpConfig>,
    /// Device-local provider home that Ganbaru owns, set when a launch is resolved and never
    /// stored. For a Grok instance with an API key it replaces `provider_home`, so a browser
    /// login kept in the user's Grok home cannot outrank the key, and only the launched process
    /// writes it.
    #[serde(skip)]
    pub private_home: Option<String>,
    #[serde(flatten)]
    pub unknown_fields: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilitySupport {
    pub capability: ProviderCapability,
    pub supported: bool,
    pub explanation: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilities {
    pub entries: Vec<ProviderCapabilitySupport>,
}

impl ProviderCapabilities {
    pub fn supports(&self, capability: ProviderCapability) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.capability == capability && entry.supported)
    }
}

/// Enforcement boundaries a provider adapter can prove for organizational work.
///
/// These declarations are distinct from protocol feature flags. A false value
/// is a hard enforcement limit, not an indication that discovery is incomplete.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderAuthoritySupport {
    /// The adapter can run an agent from an application-managed neutral
    /// directory without receiving project-folder or persistent-scratch grants.
    pub isolated_conversation: bool,
    pub internal_host_tools: bool,
    pub deny_shell: bool,
    pub read_only_root: bool,
    pub writable_root: bool,
    pub confined_commands: bool,
    pub network_boundary: bool,
    pub classified_publish: bool,
    /// Every shell command the provider can run reaches Ganbaru's permission handler and is
    /// never approved by the provider itself, so a person approves each command.
    #[serde(default)]
    pub person_approved_commands: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderFamilyMetadataRead {
    pub family_id: ProviderFamilyId,
    pub display_name: String,
    pub configuration_schema_version: u32,
    pub supported_platforms: Vec<String>,
    pub minimum_tested_cli_version: Option<String>,
    /// The newest CLI version the replay transcripts and focused tests cover.
    #[serde(default)]
    pub maximum_tested_cli_version: Option<String>,
    /// The command that updates the provider's CLI to its newest version, shown next to
    /// version notices; `None` when the provider has no known update command.
    #[serde(default)]
    pub update_command: Option<String>,
    /// How to install the provider's CLI on this device's platform, shown when its program is
    /// missing; `None` when the provider documents no installer.
    #[serde(default)]
    pub install_guide: Option<ProviderInstallGuide>,
    pub default_executable_candidates: Vec<String>,
    /// The folder the CLI keeps its sign-in in, which a configuration can replace; `None` when
    /// the program has no such setting.
    #[serde(default)]
    pub home: Option<ProviderHomeSetting>,
    /// Whether agent runs keep only the listed preferences of the CLI's configuration file.
    #[serde(default)]
    pub filters_preferences: bool,
    /// Whether an installed CLI gets a configuration without the person asking for one.
    #[serde(default)]
    pub automatic_setup: bool,
    pub implementation_status: ProviderImplementationStatus,
    pub maturity: ProviderMaturity,
    pub protocol_name: String,
    pub potential_capabilities: Vec<ProviderCapability>,
    pub unavailable_reason: Option<String>,
}

/// How a provider's CLI learns which folder keeps its sign-in.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHomeSetting {
    /// The environment variable the CLI reads the folder from.
    pub variable: String,
    /// Whether a configuration may set the folder only through its home field, never as an
    /// environment variable.
    pub reserved: bool,
}

/// The provider's own install instructions for its CLI.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstallGuide {
    /// The terminal this platform runs the commands in.
    pub shell: ProviderInstallShell,
    /// The installer command the provider documents for this platform's terminal.
    pub command: String,
    /// The command that signs the person in to their provider account once the CLI is installed.
    pub sign_in_command: String,
    /// The sign-in command for a terminal opened right after the installer ran, which names the
    /// installed program by its folder when the installer leaves that folder off `PATH`.
    pub sign_in_after_install_command: String,
    /// The provider documentation page about installing the CLI.
    pub docs_url: String,
    /// A tool the installer needs that this device lacks, installed first. The registry names
    /// every tool an installer needs, and the settings read keeps it only while discovery
    /// cannot find its program.
    #[serde(default)]
    pub requirement: Option<ProviderInstallRequirement>,
}

/// A tool a provider installer needs, such as Node.js for an npm package.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInstallRequirement {
    /// The tool's name as people know it.
    pub name: String,
    /// The program discovery looks for to tell whether the tool is installed.
    pub program: String,
    /// The command that installs the tool in the guide's terminal.
    pub command: String,
}

/// The terminal a provider's install and sign-in commands are written for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderInstallShell {
    /// A Linux or macOS terminal running a POSIX shell.
    Terminal,
    /// Windows PowerShell.
    #[serde(rename = "powershell")]
    PowerShell,
}

/// How a provider authenticates the sessions it starts, when the driver can tell.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAuthSource {
    /// An API key the provider configuration supplies through its environment.
    ApiKey,
    /// The account login the CLI keeps in its own home.
    AccountLogin,
    /// A cloud project the provider configuration names, billed by the cloud vendor.
    CloudProject,
    /// A model provider of the person's own that the provider configuration names, with or
    /// without a key.
    ModelProvider,
}

/// Whom the account behind a provider configuration may work for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAccountUse {
    /// An API key whose vendor lets its holder serve other people.
    ServesOthers,
    /// A key or sign-in that draws on a personal plan.
    OwnerOnly,
    /// An account sign-in.
    Subscription,
    /// Nothing tells which account a run uses, which counts as a subscription.
    Unknown,
}

/// What the signed-in account pays for the provider, when the CLI reports it. The app ranks
/// providers by it, so only a plan the provider names as free ranks below an unknown one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderAccountPlan {
    /// A paid plan of the provider, such as a ChatGPT or Claude subscription.
    Subscription,
    /// Usage billed to an API key.
    ApiKey,
    /// The provider's free plan.
    Free,
}

/// Where a probed CLI version falls against the provider family's compatibility range.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderVersionAdmission {
    /// At or above the minimum and at or below the newest tested version.
    Supported,
    /// Newer than the newest tested version and below any ceiling; sessions still start.
    UntestedNewer,
    /// Below the minimum; sessions are refused.
    BelowMinimum,
    /// At or above the ceiling of a protocol line Ganbaru has no runtime for; sessions are
    /// refused.
    AtOrAboveCeiling,
    /// The version output could not be read.
    Unreadable,
}

/// A newer release of a provider CLI than the one the last probe found, inside the family's
/// supported range.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUpdateRead {
    pub instance_id: ProviderInstanceId,
    pub current_version: String,
    pub latest_version: String,
    /// The provider's own update command, as the person would type it; `None` for an agent whose
    /// newer release only the ACP registry names.
    pub update_command: Option<String>,
    /// Whether Ganbaru can run the update command; `false` when a package manager or the
    /// system owns the install and updates it instead.
    pub runs_in_app: bool,
    /// The provider's notes for the new release, or its changelog page when it has no address
    /// per release; `None` when the provider publishes no changelog for its CLI.
    #[serde(default)]
    pub changelog_url: Option<String>,
}

/// How running a provider's update command ended.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUpdateRunRead {
    pub successful: bool,
    /// The last lines the command wrote, kept when it failed so the reason stays visible.
    pub output: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProbeResult {
    pub instance_id: ProviderInstanceId,
    pub state: ProbeState,
    pub version: Option<String>,
    pub negotiated_protocol_version: Option<String>,
    pub account_label: Option<String>,
    /// How sessions authenticate; `None` when the driver cannot tell.
    #[serde(default)]
    pub auth_source: Option<ProviderAuthSource>,
    /// The account's plan; `None` when the driver cannot tell.
    #[serde(default)]
    pub account_plan: Option<ProviderAccountPlan>,
    pub capabilities: ProviderCapabilities,
    pub authority_support: ProviderAuthoritySupport,
    pub checked_at: UtcTimestamp,
    pub detail: Option<String>,
    /// The probed version against the family's compatibility range; `None` for families
    /// without a range or when no version was read.
    #[serde(default)]
    pub version_admission: Option<ProviderVersionAdmission>,
    /// The oldest CLI version every agent launch on this device accepts, present only when
    /// the probed version is older, so agent runs fail while direct threads still start.
    #[serde(default)]
    pub agent_minimum_version: Option<String>,
    /// The command that brings the probed version into the supported range, present only when it
    /// is not the family's own update command.
    #[serde(default)]
    pub update_command: Option<String>,
    /// Usage limits the provider reported during the probe; `None` when it cannot report them
    /// without a turn. The app keeps them as the device's newest limit observation rather
    /// than inside the stored probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_limits: Option<crate::events::RateLimitStatusEvent>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoiceOption {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ModelOptionDefinition {
    Boolean {
        key: String,
        label: String,
        description: Option<String>,
        default_value: Option<bool>,
    },
    Choice {
        key: String,
        label: String,
        description: Option<String>,
        options: Vec<ModelChoiceOption>,
        default_value: Option<String>,
    },
    MultipleChoice {
        key: String,
        label: String,
        description: Option<String>,
        options: Vec<ModelChoiceOption>,
        default_value: Vec<String>,
    },
    IntegerRange {
        key: String,
        label: String,
        description: Option<String>,
        minimum: i64,
        maximum: i64,
        step: i64,
        default_value: Option<i64>,
    },
    Text {
        key: String,
        label: String,
        description: Option<String>,
        default_value: Option<String>,
        allow_empty: bool,
    },
    Unknown {
        key: String,
        label: String,
        raw_kind: String,
        schema_version: u32,
        data: Value,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ModelOptionValue {
    Boolean(bool),
    Choice(String),
    MultipleChoice(Vec<String>),
    Integer(i64),
    Text(String),
    Unknown(VersionedJson),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptionSelection {
    pub key: String,
    pub value: ModelOptionValue,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModel {
    pub id: ModelId,
    pub display_name: String,
    pub description: Option<String>,
    pub context_limit: Option<u64>,
    pub availability: super::ModelAvailability,
    pub capabilities: Vec<ProviderCapability>,
    pub options: Vec<ModelOptionDefinition>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelCatalog {
    pub instance_id: ProviderInstanceId,
    pub models: Vec<ProviderModel>,
    /// The entry of `models` that runs when nothing names a model, chosen by Ganbaru from the
    /// catalog instead of following the provider's own default, which changes with whatever was
    /// last picked in the provider's tool.
    #[serde(default)]
    pub recommended_model_id: Option<ModelId>,
    pub source: ModelCatalogSource,
    pub discovered_at: UtcTimestamp,
    pub stale: bool,
}

impl ProviderModelCatalog {
    /// Removes models that the provider has explicitly deprecated.
    ///
    /// Deprecated entries are provider migration hints, not selectable Chat
    /// models. Filtering them at the catalog boundary keeps every consumer
    /// consistent while retaining unavailable and stale model semantics.
    pub fn without_deprecated_models(mut self) -> Self {
        self.models
            .retain(|model| model.availability != super::ModelAvailability::Deprecated);
        self
    }
}
