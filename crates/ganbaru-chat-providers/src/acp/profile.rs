//! What sets one ACP agent family apart from the others, as data.
//!
//! The shared runtime reads a family's facts from its [`AcpProfile`] and never compares family
//! ids. Behavior that data cannot express is a typed function field.

use super::confinement::AcpFolderAccess;
use super::executable::AcpProviderAbout;
use super::protocol::AcpProviderSettings;
use crate::events::ThreadUsageUpdatedEvent;
use crate::family::ProviderFamily;
use crate::models::*;
use crate::process::ProviderProcessHandle;
use agent_client_protocol::schema::v1::{ClientCapabilities, FileSystemCapabilities};
use ganbaru_sandbox::SandboxHelper;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// The facts and hooks of one ACP agent family.
pub struct AcpProfile {
    pub family: ProviderFamily,
    pub program: AcpProgram,
    pub sign_in: AcpSignIn,
    pub session: AcpSessionTraits,
    /// Covered project paths the agent loads, from its vendor's documentation.
    pub project_paths: &'static [ProviderConfigurationPath],
    /// How agent runs are confined; `None` for a family whose agents only hold conversations.
    pub confinement: Option<AcpConfinement>,
}

/// How a family's program is checked and started.
pub struct AcpProgram {
    /// Reads the version from the program before it starts over ACP. Without it the version
    /// comes from the `agentInfo` of `initialize`.
    pub probe: Option<AcpProbe>,
    /// Adds what the family's launch needs to the process environment.
    pub prepare_environment: Option<AcpEnvironmentPreparation>,
    pub spawn: AcpSpawn,
    /// Names the account and store whose native sessions a configuration can resume.
    pub continuation_group: AcpContinuationGroup,
}

pub type AcpProbeFuture<'a> =
    Pin<Box<dyn Future<Output = ChatResult<AcpProviderAbout>> + Send + 'a>>;
pub type AcpProbe = for<'a> fn(&'a Path, &'a Path, BTreeMap<String, String>) -> AcpProbeFuture<'a>;
pub type AcpEnvironmentPreparation =
    fn(&ProviderInstanceConfig, &mut BTreeMap<String, String>) -> ChatResult<()>;
pub type AcpSpawn =
    fn(&ProviderInstanceConfig, &AcpProviderSettings, &Path) -> ChatResult<ProviderProcessHandle>;
pub type AcpContinuationGroup = fn(
    &ProviderInstanceConfig,
    &AcpProviderSettings,
    Option<&str>,
) -> ChatResult<ContinuationGroupId>;

/// Which advertised `authMethods` entry a session uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpSignIn {
    /// The method the person configured, if any. Ganbaru never picks one itself.
    Configured,
    /// The method of the CLI's own account sign-in, or of an API key when one is configured.
    Vendor {
        account_method: &'static str,
        api_key: Option<AcpApiKey>,
    },
}

/// An API key the agent reads from its environment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcpApiKey {
    pub variable: &'static str,
    pub method: &'static str,
}

impl AcpApiKey {
    /// Whether the environment a process starts with carries a non-blank key.
    ///
    /// Only the launched environment counts: the app's own environment reaches the process only
    /// through a configured entry, so a key that is not configured never selects key
    /// authentication. Names match case-insensitively only where the platform does.
    pub fn is_configured(&self, environment: &BTreeMap<String, String>) -> bool {
        environment.iter().any(|(name, value)| {
            let matches = if cfg!(windows) {
                name.eq_ignore_ascii_case(self.variable)
            } else {
                name == self.variable
            };
            matches && !value.trim().is_empty()
        })
    }
}

/// Reads the usage of a turn from a `session/prompt` result and the model's context window.
pub type AcpPromptUsage = fn(&serde_json::Value, Option<u64>) -> Option<ThreadUsageUpdatedEvent>;

/// How a family's sessions differ from the base protocol.
pub struct AcpSessionTraits {
    pub callbacks: AcpClientCallbacks,
    /// Whether a session that names no models still opens, with none to offer.
    pub models_optional: bool,
    /// Reads what a turn used from the `session/prompt` result and the model's context window,
    /// for an agent that reports usage there instead of in `usage_update`.
    pub prompt_usage: Option<AcpPromptUsage>,
    /// Whether the agent streams reasoning as `agent_thought_chunk` from its first turn.
    pub streams_reasoning: bool,
    /// Whether the agent asks questions, sends plans, and reports edits through vendor
    /// extensions.
    pub structured_extensions: bool,
    pub mentions: AcpMentions,
    pub requests: &'static [(&'static str, AcpRequestExtension)],
}

/// The file and terminal callbacks a family's agents are offered in `initialize`.
///
/// A callback that is not offered is refused when the agent calls it anyway.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcpClientCallbacks {
    pub read_files: bool,
    pub write_files: bool,
    pub terminals: bool,
}

impl AcpClientCallbacks {
    pub const ALL: Self = Self {
        read_files: true,
        write_files: true,
        terminals: true,
    };

    /// For an agent that works with its own file and command tools.
    pub const NONE: Self = Self {
        read_files: false,
        write_files: false,
        terminals: false,
    };

    /// The offer as ACP capabilities. A session whose folder access runs no commands passes
    /// false for `runs_commands`, which leaves terminals out.
    pub fn capabilities(self, runs_commands: bool) -> ClientCapabilities {
        let files = FileSystemCapabilities::new()
            .read_text_file(self.read_files)
            .write_text_file(self.write_files);
        ClientCapabilities::new()
            .fs(files)
            .terminal(self.terminals && runs_commands)
    }

    /// Whether the agent may send `method`. Only file and terminal callbacks are offers.
    pub fn allows(self, method: &str) -> bool {
        match method {
            "fs/read_text_file" => self.read_files,
            "fs/write_text_file" => self.write_files,
            _ if method.starts_with("terminal/") => self.terminals,
            _ => true,
        }
    }
}

/// How workspace mentions reach the agent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpMentions {
    /// As `resource_link` prompt blocks, which every ACP agent takes.
    ResourceLinks,
    /// As `@path` lines in the prompt text.
    PathsInText,
}

/// Vendor requests the runtime answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpRequestExtension {
    QuestionForm,
    Plan,
    /// Refused without a note in the conversation, because the agent then asks another way.
    Declined,
}

/// The kernel confinement of a family's agent runs.
pub struct AcpConfinement {
    /// Agent provider named in confinement refusals.
    pub provider: &'static str,
    /// The helper a launch with the given access runs under, or a refusal.
    pub(super) helper: fn(
        Option<AcpFolderAccess>,
        Option<&'static SandboxHelper>,
    ) -> ChatResult<Option<&'static SandboxHelper>>,
    /// Boundaries an agent holds, given whether the sandbox confines its process.
    pub authority_support: fn(bool) -> ProviderAuthoritySupport,
}

impl AcpProfile {
    pub fn request(&self, method: &str) -> Option<AcpRequestExtension> {
        self.session
            .requests
            .iter()
            .find(|(name, _)| *name == method)
            .map(|(_, extension)| *extension)
    }

    /// Where `version` falls in the supported range; `None` without a range.
    pub fn admit_version(&self, version: &str) -> ChatResult<Option<ProviderVersionAdmission>> {
        self.family
            .versions
            .as_ref()
            .map(|versions| (versions.admit)(&versions.range, version))
            .transpose()
    }

    /// How a configuration authenticates, for a family that takes an account or an API key.
    pub fn auth_source(
        &self,
        configuration: &ProviderInstanceConfig,
    ) -> Option<ProviderAuthSource> {
        let AcpSignIn::Vendor {
            api_key: Some(api_key),
            ..
        } = self.sign_in
        else {
            return None;
        };
        Some(if api_key.is_configured(&configuration.environment) {
            ProviderAuthSource::ApiKey
        } else {
            ProviderAuthSource::AccountLogin
        })
    }
}
