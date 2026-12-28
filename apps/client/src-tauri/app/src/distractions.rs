//! Distraction blocking. Rules live in the vault's SQLite database; desktop modules enforce
//! browser and app rules from local state files, and Android drives the native blocker.
//! Contracts, application rules, budget matching, usage normalization, and elapsed accounting
//! come from `ganbaru-distractions`. Each device keeps its usage samples and replicates daily
//! usage totals, so budgets count every enrolled device.

#[cfg(desktop)]
use chrono::{DateTime, SecondsFormat, Utc};
#[cfg(desktop)]
use ganbaru_vault::{self as vault, access::VaultAccess};
#[cfg(desktop)]
use serde_json::Value;
#[cfg(all(desktop, target_os = "linux"))]
use sha2::{Digest, Sha256};
#[cfg(desktop)]
use std::collections::{HashMap, HashSet};
#[cfg(desktop)]
use std::path::{Path, PathBuf};
#[cfg(desktop)]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(any(target_os = "android", all(test, not(target_os = "ios"))))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) mod android;
#[cfg(desktop)]
mod authorization;
#[cfg(desktop)]
pub(crate) mod catalog;
#[cfg(desktop)]
pub(crate) mod commands;
#[cfg(desktop)]
pub(crate) mod extension_install;
pub(crate) mod focus_pause;
#[cfg(desktop)]
mod foreground;
pub(crate) mod handles;
#[cfg(desktop)]
pub(crate) mod limits_read;
#[cfg(any(test, mobile))]
pub(crate) mod mobile_commands;
#[cfg(desktop)]
pub(crate) mod notices;
#[cfg(desktop)]
mod process_control;
#[cfg(desktop)]
mod processes;
pub(crate) mod rule_commands;
pub(crate) mod rule_store;
#[cfg(desktop)]
pub(crate) mod runtime;
pub(crate) mod service;
#[cfg(all(desktop, target_os = "linux"))]
mod session_anchors;
#[cfg(desktop)]
pub(crate) mod spool;
#[cfg(desktop)]
pub(crate) mod state_files;
pub(crate) mod usage_totals;

pub(crate) use ganbaru_distractions::limits;

/// The limit parse failure last logged, so reads repeating on a timer report it once.
#[cfg(any(desktop, target_os = "android"))]
static LIMIT_PARSE_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The persisted usage limits for an enforcement loop, or limits off when they do not parse, so
/// a limit failure costs budgets alone and phase enforcement keeps running.
#[cfg(any(desktop, target_os = "android"))]
pub(crate) fn limits_or_phase_only(root: &serde_json::Value) -> limits::LimitsConfig {
    let parsed = limits::parse_config(root);
    let mut logged = LIMIT_PARSE_FAILURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match parsed {
        Ok(config) => {
            *logged = None;
            config
        }
        Err(error) => {
            if logged.as_deref() != Some(error.as_str()) {
                eprintln!("Usage limits are off until they parse: {error}");
                *logged = Some(error);
            }
            limits::LimitsConfig {
                enabled: false,
                items: Vec::new(),
            }
        }
    }
}

#[cfg(desktop)]
use ganbaru_distractions::{contracts, rules, usage};

#[cfg(desktop)]
use contracts::DistractionsExtensionConnectionFile;
#[cfg(all(desktop, target_os = "linux"))]
use contracts::ObservedDesktopProcess;
#[cfg(desktop)]
#[allow(unused_imports)]
pub use contracts::{
    DistractionsCloseDesktopAppRequest, DistractionsDesktopAppCandidate,
    DistractionsDesktopAppRuleInput, DistractionsDesktopBlockEventInput,
    DistractionsDesktopRuleIdentity, DistractionsExtensionStatus,
    DistractionsForegroundDesktopAppExpectation, DistractionsForegroundDesktopAppStatus,
    DistractionsLimitState, DistractionsLimitStateItem, DistractionsRunningDesktopAppMatch,
    DistractionsRuntimeState, DistractionsUsageSampleInput, DistractionsUsageSampleRow,
};

#[cfg(desktop)]
use authorization::{load_close_authorization, validate_names_authorized};
#[cfg(desktop)]
use foreground::{close_current_foreground_desktop_app, foreground_desktop_app_status};
#[cfg(desktop)]
use processes::list_blocked_desktop_app_matches;
#[cfg(all(desktop, target_os = "linux"))]
use processes::{observe_linux_process, read_linux_process_names};
#[cfg(all(desktop, target_os = "linux"))]
use rules::desktop_rule_matchers;
#[cfg(all(desktop, target_os = "linux"))]
use rules::is_protected_observed_process_name;
#[cfg(desktop)]
use rules::{
    app_name_key, foreground_expectation_matches, foreground_status_from_parts,
    foreground_status_match_names, is_protected_desktop_app_candidate,
    is_protected_desktop_app_name, normalize_app_candidate_name, normalize_process_match_name,
    normalize_process_match_names, trusted_process_match_names,
    unavailable_foreground_desktop_app_status, validate_foreground_status_is_closeable,
};
#[cfg(desktop)]
use service::DistractionsService;
#[cfg(all(desktop, target_os = "linux"))]
use session_anchors::{
    SessionAnchors, current_session_anchors, drop_anchored_matches, refuse_anchored_close,
};
#[cfg(desktop)]
use state_files::{limit_state_path, read_fresh_limit_state, read_fresh_runtime_state, state_path};

#[cfg(desktop)]
use limits::is_valid_local_date;

#[cfg(all(desktop, test))]
use state_files::{
    clear_enforcement_state_files, extension_status_at, extension_status_from_file_contents,
    validate_limit_state,
};

#[cfg(all(desktop, test))]
use catalog::sort_and_deduplicate_candidates;

#[cfg(all(desktop, test, unix))]
use state_files::write_text_file_atomically;

#[cfg(all(desktop, test, target_os = "linux"))]
use catalog::{parse_desktop_entry, process_name_from_exec};

#[cfg(all(desktop, test))]
use authorization::configured_close_authorization;

#[cfg(all(desktop, test))]
use catalog::DesktopCatalogIndex;

#[cfg(all(desktop, test, target_os = "linux"))]
use process_control::{
    DesktopProcessController, DesktopProcessSignal, close_desktop_process_with,
    validate_observed_close_process,
};

#[cfg(desktop)]
const STATE_FILE: &str = "distractions-state.json";
#[cfg(desktop)]
const EXTENSION_CONNECTION_FILE: &str = "distractions-extension-status.json";
#[cfg(desktop)]
const LIMIT_STATE_FILE: &str = "distractions-limit-state.json";
#[cfg(desktop)]
const RULES_FILE: &str = "distractions-rules.json";
#[cfg(desktop)]
const LIMIT_STATE_STALE_SECONDS: i64 = 20;
#[cfg(desktop)]
const EXTENSION_CONNECTION_STALE_SECONDS: i64 = 60;
#[cfg(desktop)]
const ACTIVE_STATE_STALE_SECONDS: i64 = 45;
#[cfg(desktop)]
static DESKTOP_APP_LIST_GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(desktop)]
fn now_utc() -> DateTime<Utc> {
    std::time::SystemTime::now().into()
}

#[cfg(desktop)]
fn now_epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

#[cfg(all(desktop, test))]
mod tests;
