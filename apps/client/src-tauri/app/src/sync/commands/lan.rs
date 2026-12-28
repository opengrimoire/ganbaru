//! Commands that pair and enroll devices, and that open the firewall of a Linux desktop.

use ganbaru_peers::SyncServices;
#[cfg(desktop)]
use ganbaru_peers::sync::lan::PairingInvitationView;
use ganbaru_peers::sync::lan::PairingStatus;
#[cfg(target_os = "linux")]
use ganbaru_sync_network::network_access;
use tauri::State;

#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn sync_create_pairing_invitation(
    peers: State<'_, SyncServices>,
) -> Result<PairingInvitationView, String> {
    ganbaru_peers::sync::lan::sync_create_pairing_invitation(&peers).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn sync_grant_network_access(
    peers: State<'_, SyncServices>,
) -> Result<network_access::NetworkAccessStatus, String> {
    ganbaru_peers::sync::lan::sync_grant_network_access(&peers).await
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub(crate) async fn sync_revoke_network_access(
    peers: State<'_, SyncServices>,
) -> Result<network_access::NetworkAccessStatus, String> {
    ganbaru_peers::sync::lan::sync_revoke_network_access(&peers).await
}

#[tauri::command]
pub(crate) fn sync_decode_pairing_qr(
    width: usize,
    height: usize,
    luma: Vec<u8>,
) -> Result<String, String> {
    ganbaru_peers::sync::lan::sync_decode_pairing_qr(width, height, luma)
}

#[tauri::command]
pub(crate) async fn sync_enroll(
    peers: State<'_, SyncServices>,
    invitation: String,
    device_label: String,
) -> Result<(), String> {
    ganbaru_peers::sync::lan::sync_enroll(&peers, invitation, device_label).await
}

/// Code this device shows while it enrolls with the invitation. The coordinator shows the same
/// code only for a request signed with this device's certificate.
#[tauri::command]
pub(crate) fn sync_enrollment_code(
    peers: State<'_, SyncServices>,
    invitation: String,
) -> Result<String, String> {
    ganbaru_peers::sync::lan::sync_enrollment_code(&peers, invitation)
}

/// Answers the enrollment waiting on this coordinator.
#[cfg(desktop)]
#[tauri::command]
pub(crate) fn sync_respond_enrollment(
    peers: State<'_, SyncServices>,
    request_id: String,
    approve: bool,
) -> Result<(), String> {
    ganbaru_peers::sync::lan::sync_respond_enrollment(&peers, request_id, approve)
}

#[tauri::command]
pub(crate) fn sync_suggested_device_name() -> String {
    ganbaru_peers::sync::lan::sync_suggested_device_name()
}

#[tauri::command]
pub(crate) fn sync_pairing_status(peers: State<'_, SyncServices>) -> Result<PairingStatus, String> {
    ganbaru_peers::sync::lan::sync_pairing_status(&peers)
}

#[tauri::command]
pub(crate) fn sync_leave(peers: State<'_, SyncServices>, device_id: String) -> Result<(), String> {
    ganbaru_peers::sync::lan::sync_leave(&peers, device_id)
}

/// Keeps this device's copy of the synced vault as a vault of its own, for when its coordinator
/// is gone for good: it forgets the coordinator and every enrolled peer, and its copy stays as it
/// is, writable like any vault.
#[tauri::command]
pub(crate) fn sync_recover_local_copy(peers: State<'_, SyncServices>) -> Result<(), String> {
    ganbaru_peers::sync::lan::sync_recover_local_copy(&peers)
}
