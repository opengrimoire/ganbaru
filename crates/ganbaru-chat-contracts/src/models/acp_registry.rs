//! The public registry of ACP agents as the picker in Settings shows it.

use super::ids::ProviderFamilyId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The agents this device can add from the registry, read from the network at most once a day.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistryRead {
    /// When the list was downloaded, in milliseconds since the Unix epoch.
    pub fetched_at_ms: i64,
    /// Whether the list is older than a day because the registry could not be read now.
    pub stale: bool,
    pub agents: Vec<AcpRegistryAgentRead>,
    /// Agents that Ganbaru supports as a family of its own, which a search leads to.
    pub family_agents: Vec<AcpRegistryFamilyAgentRead>,
}

/// One agent that runs on this platform, with the configuration that picking it fills in.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistryAgentRead {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
    pub license: Option<String>,
    /// The vendor's page for the agent, always `https`.
    pub page_url: Option<String>,
    /// Where this device already has the program, or `None` when the search finds none.
    pub installed_path: Option<String>,
    /// The program name the registry suggests, which the search path resolves.
    pub program: String,
    pub launch_arguments: Vec<String>,
    pub environment: BTreeMap<String, String>,
    /// The command that installs the exact listed version, or `None` for an agent the vendor
    /// distributes as a download.
    pub install_command: Option<String>,
}

/// A registry entry whose agent has a family of its own in Ganbaru.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistryFamilyAgentRead {
    pub id: String,
    pub name: String,
    pub family_id: ProviderFamilyId,
}
