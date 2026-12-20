//! What sets one ACP agent family apart from the others, as data.
//!
//! The shared runtime reads a family's facts from its [`AcpProfile`] and never compares family
//! ids. Behavior that data cannot express is a typed function field.

use super::executable::AcpProviderAbout;
use super::protocol::AcpProviderSettings;
use crate::events::ThreadUsageUpdatedEvent;
use crate::family::ProviderFamily;
use crate::models::*;
use crate::process::ProviderProcessHandle;
use agent_client_protocol::schema::v1::{ClientCapabilities, FileSystemCapabilities};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// The facts and hooks of one ACP agent family.
pub struct AcpProfile {
    pub family: ProviderFamily,
    pub program: AcpProgram,
    pub sign_in: AcpSignIn,
    /// Whether a run with an API key needs a home of its own, because the CLI prefers the account
    /// signed in to its usual home.
    pub private_home_for_api_key: bool,
    pub session: AcpSessionTraits,
    /// Covered project paths the agent loads, from its vendor's documentation.
    pub project_paths: &'static [ProviderConfigurationPath],
    /// Whether the launch can keep the configuration of a folder out of the session.
    pub project_restriction: ProjectConfigurationRestriction,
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
    fn(&ProviderInstanceConfig, AcpLaunchFolder<'_>) -> ChatResult<ProviderProcessHandle>;
pub type AcpContinuationGroup = fn(
    &ProviderInstanceConfig,
    &AcpProviderSettings,
    Option<&str>,
) -> ChatResult<ContinuationGroupId>;

/// The folder an agent starts in, and whether it may load the configuration it finds there.
#[derive(Clone, Copy, Debug)]
pub struct AcpLaunchFolder<'a> {
    pub path: &'a Path,
    pub project_configuration: ProjectConfigurationAccess,
}

/// How a session signs in, and which advertised `authMethods` entry it sends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpSignIn {
    /// The method the person configured, if any. Ganbaru never picks one itself.
    Configured,
    /// The CLI's own account sign-in, or a credential when the configuration has one.
    Vendor {
        account: AcpAccountSignIn,
        /// What a configuration can use instead of the account, the first complete one first.
        credentials: &'static [AcpCredential],
    },
}

/// How a session uses the account the person signed in to with the vendor's own command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpAccountSignIn {
    /// Through this method, which the agent advertises only while an account is signed in.
    Method(&'static str),
    /// By itself. The agent advertises its sign-in methods at any time and each of them starts
    /// a sign-in, so none is sent.
    Saved,
}

/// A credential the agent reads from its environment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcpCredential {
    /// Every variable the agent needs for it.
    pub variables: &'static [&'static str],
    /// The authentication method that uses it, or `None` for an agent that uses it by itself.
    pub method: Option<&'static str>,
    pub source: ProviderAuthSource,
}

impl AcpCredential {
    /// Whether the environment a process starts with carries a value for every variable.
    ///
    /// Only the launched environment counts: the app's own environment reaches the process only
    /// through a configured entry, so a key that is not configured never selects key
    /// authentication. Names match case-insensitively only where the platform does.
    pub fn is_configured(&self, environment: &BTreeMap<String, String>) -> bool {
        self.variables.iter().all(|variable| {
            environment.iter().any(|(name, value)| {
                let matches = if cfg!(windows) {
                    name.eq_ignore_ascii_case(variable)
                } else {
                    name == variable
                };
                matches && !value.trim().is_empty()
            })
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
    /// Whether the models come from the `model` config option, because the `models` state of
    /// the agent repeats each model once per effort.
    pub models_in_options: bool,
    /// Reads what a turn used from the `session/prompt` result and the model's context window,
    /// for an agent that reports usage there instead of in `usage_update`.
    pub prompt_usage: Option<AcpPromptUsage>,
    /// Whether the agent streams reasoning as `agent_thought_chunk` from its first turn.
    pub streams_reasoning: bool,
    /// Whether the agent asks questions, sends plans, and reports edits through vendor
    /// extensions.
    pub structured_extensions: bool,
    pub steering: AcpSteering,
    /// The config option that turns approvals off, for an agent that has one.
    pub approvals: Option<AcpApprovalOption>,
    /// The agent mode that holds an organizational conversation. A session that does not offer
    /// it is refused.
    pub conversation_mode: Option<&'static str>,
    /// The client capability metadata that tells the agent a person drives the session, for an
    /// agent that takes every other client for automation.
    pub person_driven_metadata: Option<fn() -> serde_json::Value>,
    /// Whether a session is looked up in `session/list` before it loads, because the agent
    /// answers `session/load` for an unknown session with an empty one.
    pub lists_before_load: bool,
    pub mentions: AcpMentions,
    /// The prefix the agent puts before the tools of the MCP server of this name, for an agent
    /// whose calls the router checks in an organizational conversation.
    pub host_tool_prefix: Option<fn(&str) -> String>,
    pub requests: &'static [(&'static str, AcpRequestExtension)],
}

/// How an agent takes a message for the running turn. ACP declares no such capability, so each
/// family states it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcpSteering {
    None,
    /// As another `session/prompt`, which takes over the running turn.
    NextPrompt,
    /// Through this vendor request, which leaves the running prompt in place.
    Request(&'static str),
}

impl AcpSteering {
    pub fn is_supported(self) -> bool {
        self != Self::None
    }
}

/// A select config option that decides whether the agent asks before it acts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AcpApprovalOption {
    pub id: &'static str,
    /// The value that makes the agent ask.
    pub ask: &'static str,
    /// The value that lets the agent act alone, which only full access sends.
    pub allow_all: &'static str,
    /// Whether an agent without the option asks. Otherwise a session that has to ask is refused.
    pub missing_asks: bool,
    /// The value in an organizational conversation.
    pub conversation: &'static str,
    /// Whether custom permissions in a direct thread leave the option to the agent's own settings.
    pub custom_keeps_settings: bool,
}

impl AcpApprovalOption {
    /// Whether the session modes of the agent are its approvals, so none of them is a Plan or a
    /// Build mode.
    pub fn is_session_mode(self) -> bool {
        self.id == "mode"
    }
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

    /// The offer as ACP capabilities.
    pub fn capabilities(self) -> ClientCapabilities {
        let files = FileSystemCapabilities::new()
            .read_text_file(self.read_files)
            .write_text_file(self.write_files);
        ClientCapabilities::new().fs(files).terminal(self.terminals)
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

    /// How a configuration authenticates, for a family that takes an account or a credential.
    pub fn auth_source(
        &self,
        configuration: &ProviderInstanceConfig,
    ) -> Option<ProviderAuthSource> {
        let AcpSignIn::Vendor { credentials, .. } = self.sign_in else {
            return None;
        };
        Some(
            credentials
                .iter()
                .find(|credential| credential.is_configured(&configuration.environment))
                .map_or(ProviderAuthSource::AccountLogin, |credential| {
                    credential.source
                }),
        )
    }
}
