//! Semantic Focus execution. Application adapters supply authorized transactions
//! and native Calendar/activity observations; callers cannot submit history writes.

mod models;
pub use models::*;
mod decisions;
mod persistence;
pub use persistence::{focus_read_execution_snapshot, focus_read_execution_snapshot_tx};
mod mutations;
mod service;
pub use service::{
    focus_apply_observation_tx, focus_execute_command_tx, focus_read_command_receipt_tx,
};
mod activity;
mod activity_segments;
mod companion;
mod control;
mod follow;
pub use activity::{
    FOCUS_ACTIVITY_PAUSED_GRACE_MS, FOCUS_ACTIVITY_RUNNING_GRACE_MS, FocusActivityProjection,
    FocusActivityState, FocusDeviceActivity, focus_activity_projection,
    focus_read_other_device_activity, focus_write_device_activity_tx,
};
pub(crate) use activity_segments::load_open_run_segments_tx;
pub use activity_segments::{FocusActivityPause, FocusActivitySegment};
pub use companion::{
    FocusCompanion, FocusCompanionNext, FocusControlOutcome, FocusControlRejection,
    FocusHandledRequest, focus_announced_next, focus_record_control_outcome_tx,
};
pub use control::{
    FOCUS_CONTROL_TIMEOUT_MS, FocusControlDecision, FocusControlIntent, FocusControlRequest,
    FocusControlSettlement, focus_clear_control_request_tx, focus_decide_control_request_tx,
    focus_read_control_requests, focus_read_control_settlement, focus_read_own_control_request,
    focus_settle_control_request, focus_write_control_request_tx,
};
pub use follow::{FollowedFocusRun, focus_followed_run};
mod peers;
pub use peers::{FocusPeerRun, focus_ended_peer_occurrences, focus_peer_runs};
mod adaptive;
mod calendar;
mod observations;
pub use calendar::{
    FocusCalendarCompletion, FocusCalendarReferenceChange, focus_complete_calendar_tx,
    focus_retarget_calendar_tx,
};
#[cfg(test)]
mod tests;
