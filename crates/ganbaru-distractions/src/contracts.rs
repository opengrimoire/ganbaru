//! Distraction blocker wire shapes shared by native state files, commands, and usage records.

use serde::{Deserialize, Serialize};

pub use ganbaru_distractions_authority::spool;
pub use ganbaru_distractions_authority::{
    ActivePhase, BlockingPhase, DistractionsRuntimeState, PauseReason, PhaseBlockingSettings,
    PhaseClock, RuntimeAuthority,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsExtensionConnectionFile {
    pub last_seen_at: String,
    pub last_message_type: Option<String>,
    /// Whether the user turned YouTube on in the extension. Extensions without that switch do
    /// not say.
    pub youtube_access: Option<bool>,
    /// Whether the user turned Spotify on in the extension.
    pub spotify_access: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsExtensionStatus {
    pub connected: bool,
    pub last_seen_at: Option<String>,
    pub last_message_type: Option<String>,
    /// The last known answer, also while the extension is disconnected.
    pub youtube_access: Option<bool>,
    /// The last known answer, also while the extension is disconnected.
    pub spotify_access: Option<bool>,
    pub checked_at: String,
    pub stale_seconds: i64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsUsageSampleInput {
    pub id: Option<String>,
    pub source_type: String,
    pub source_key: String,
    pub display_name: Option<String>,
    pub started_at_ms: i64,
    pub elapsed_seconds: i64,
    pub local_date: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsDesktopBlockEventInput {
    pub app_name: String,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
}

pub struct NormalizedDesktopBlockEvent {
    pub source_key: String,
    pub display_name: Option<String>,
    pub process_id: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsUsageSampleRow {
    pub id: String,
    pub source_type: String,
    pub source_key: String,
    pub display_name: Option<String>,
    pub started_at_ms: i64,
    pub elapsed_seconds: i64,
    pub local_date: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsLimitState {
    pub local_date: String,
    pub week_start_local_date: String,
    /// When these totals were read. The browser host ages the snapshot from this instant.
    pub updated_at: String,
    /// When the native owner last confirmed these totals still bind to the current rules and date
    /// after a failed read. Close authorization ages from this instant, or from `updated_at`
    /// without one.
    pub confirmed_at: Option<String>,
    pub database_path: Option<String>,
    pub configuration_digest: Option<String>,
    pub limits: Vec<DistractionsLimitStateItem>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsLimitStateItem {
    pub id: String,
    pub period: String,
    pub window_start_local_date: String,
    pub window_end_local_date: String,
    pub used_seconds: i64,
    pub limit_seconds: i64,
    pub remaining_seconds: i64,
    pub exhausted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsForegroundDesktopAppStatus {
    pub available: bool,
    pub app_name: Option<String>,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
    #[serde(skip_serializing)]
    pub process_identity: Option<String>,
    pub match_names: Vec<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsForegroundDesktopAppExpectation {
    pub app_name: Option<String>,
    pub process_name: Option<String>,
    pub process_id: Option<u32>,
    pub process_identity: Option<String>,
    pub match_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsDesktopAppCandidate {
    pub name: String,
    pub source: String,
    pub detail: Option<String>,
    pub process_names: Vec<String>,
    /// Built-in category of the app, when the catalog or its desktop entry names one.
    pub category: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsDesktopAppRuleInput {
    pub rule_identity: DistractionsDesktopRuleIdentity,
    pub name: String,
    pub match_names: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum DistractionsDesktopRuleIdentity {
    DesktopApp { rule_id: String },
    UsageLimit { rule_id: String, entry_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsRunningDesktopAppMatch {
    pub app_name: String,
    pub process_name: String,
    pub process_id: u32,
    pub process_identity: String,
    pub rule_identity: DistractionsDesktopRuleIdentity,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistractionsCloseDesktopAppRequest {
    pub process_id: u32,
    pub process_name: String,
    pub process_identity: String,
    pub rule_identity: DistractionsDesktopRuleIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedDesktopProcess {
    pub process_name: String,
    pub match_names: Vec<String>,
    pub process_identity: String,
    /// Basename of the kernel-reported executable, which the process cannot rename.
    pub executable_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DesktopRuleMatcher {
    pub app_name: String,
    pub rule_identity: DistractionsDesktopRuleIdentity,
}

#[cfg(test)]
mod tests;
