//! Capabilities, identifiers, and errors of the Pi driver.

use crate::models::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub(super) const SESSION_GRACEFUL_STOP: Duration = Duration::from_millis(500);
pub(super) const SESSION_FORCE_STOP: Duration = Duration::from_secs(2);
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn capability_kinds() -> Vec<ProviderCapability> {
    vec![
        ProviderCapability::NativeResume,
        ProviderCapability::Steering,
        ProviderCapability::DynamicModelChange,
        ProviderCapability::Images,
        ProviderCapability::FileReferences,
        ProviderCapability::Skills,
        ProviderCapability::SlashCommands,
        ProviderCapability::Approvals,
        ProviderCapability::StructuredQuestions,
        ProviderCapability::ReasoningSummaries,
        ProviderCapability::ContextUsage,
        ProviderCapability::CostReporting,
    ]
}

pub(super) fn capabilities() -> ProviderCapabilities {
    ProviderCapabilities {
        entries: capability_kinds()
            .into_iter()
            .map(|capability| ProviderCapabilitySupport {
                capability,
                supported: true,
                explanation: None,
            })
            .collect(),
    }
}

pub(super) fn canonical_workspace(workspace: &VerifiedWorkspaceContext) -> ChatResult<PathBuf> {
    let path = PathBuf::from(&workspace.canonical_path);
    if !path.is_absolute() || !path.is_dir() {
        return Err(ChatError::validation(
            "workspace.canonicalPath",
            "Pi workspace is unavailable",
        ));
    }
    std::fs::canonicalize(path).map_err(|_| {
        ChatError::validation("workspace.canonicalPath", "Pi workspace is unavailable")
    })
}

/// An ID for a session that no other process of this device uses. The extension of the session
/// repeats it, which proves that the tool check is in place.
pub(super) fn new_session_id(instance_id: &ProviderInstanceId) -> ChatResult<ProviderSessionId> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
    ProviderSessionId::new(format!(
        "pi-{}-{}-{now:x}-{sequence:x}",
        instance_id.as_str(),
        std::process::id()
    ))
    .map_err(|_| driver_state_error())
}

pub(super) fn operation_receipt(operation_id: &str, detail: &str) -> DriverOperationReceipt {
    DriverOperationReceipt {
        accepted: true,
        operation_id: operation_id.to_string(),
        detail: Some(detail.to_string()),
    }
}

pub(super) fn driver_state_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "Pi driver state is unavailable",
        false,
    )
}

pub(super) fn cancelled_error() -> ChatError {
    ChatError::new(ChatErrorCode::Cancelled, "Pi operation was cancelled", true)
}

pub(super) fn conflict(message: &str) -> ChatError {
    ChatError::new(ChatErrorCode::Conflict, message, false)
}

pub(super) fn probe_state(code: ChatErrorCode) -> ProbeState {
    match code {
        ChatErrorCode::ExecutableMissing => ProbeState::ExecutableMissing,
        ChatErrorCode::UnsupportedVersion | ChatErrorCode::Protocol => {
            ProbeState::UnsupportedVersion
        }
        ChatErrorCode::AuthenticationRequired => ProbeState::AuthenticationRequired,
        ChatErrorCode::ConfigurationInvalid | ChatErrorCode::Validation => {
            ProbeState::ConfigurationInvalid
        }
        _ => ProbeState::TransportUnavailable,
    }
}

pub(super) fn probe_detail(state: ProbeState) -> &'static str {
    match state {
        ProbeState::Healthy => "Pi is ready",
        ProbeState::ExecutableMissing => "Pi executable is unavailable",
        ProbeState::UnsupportedVersion => "Pi version or protocol is unsupported",
        ProbeState::AuthenticationRequired => "Pi provider authentication is required",
        ProbeState::ConfigurationInvalid => "Pi configuration is invalid",
        _ => "Pi is unavailable",
    }
}
