//! What Chat asks of the device that executes its work, without knowing how it is reached.

use ganbaru_sync_network::protocol::{ChatRemoteApprovalDecision, ControlMessage};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tauri::Manager;

/// The page of the live execution a device asks for.
pub(crate) struct ChatLiveRequest<'a> {
    pub executing_device_id: &'a str,
    pub assignment_id: &'a str,
    pub after_change: Option<u64>,
    pub wait: bool,
}

/// The answer a device gives to an approval the executing desktop holds open.
pub(crate) struct ChatApprovalRequest<'a> {
    pub executing_device_id: &'a str,
    pub assignment_id: &'a str,
    pub request_id: &'a str,
    pub decision: ChatRemoteApprovalDecision,
    pub provider_option_id: &'a str,
    pub command_id: &'a str,
}

/// What the executing device answers. `None` when no pinned, admitted desktop is known for that
/// device in the active vault, so nothing is dialed.
pub(crate) type LiveWorkAnswer<'a> =
    Pin<Box<dyn Future<Output = Result<Option<ControlMessage>, String>> + Send + 'a>>;

/// Reaches the desktop that executes a work assignment.
pub(crate) trait RemoteLiveWork: Send + Sync {
    /// Sends one live read to the device that executes the assignment.
    fn read<'a>(&'a self, request: ChatLiveRequest<'a>) -> LiveWorkAnswer<'a>;

    /// Sends one approval answer to the device that executes the assignment.
    fn resolve<'a>(&'a self, request: ChatApprovalRequest<'a>) -> LiveWorkAnswer<'a>;
}

/// The connection to other devices of this process.
pub(crate) type SharedRemoteLiveWork = Arc<dyn RemoteLiveWork>;

/// The connection the composition root supplied. A host without one reaches no other device.
pub(super) fn remote_live_work(app: &tauri::AppHandle) -> Result<SharedRemoteLiveWork, String> {
    app.try_state::<SharedRemoteLiveWork>()
        .map(|work| work.inner().clone())
        .ok_or_else(|| "this host reaches no other device".to_string())
}
