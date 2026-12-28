//! Commands that join or recover a vault through its server.

use ganbaru_peers::SyncServices;
use ganbaru_peers::sync::lan::receiver::ReceiveOutcome;
use tauri::State;

/// Reads the setup code an anchor server printed as a QR code from a grayscale camera frame,
/// answering its text form so scanning and pasting share one path.
#[tauri::command]
pub fn sync_decode_server_qr(width: usize, height: usize, luma: Vec<u8>) -> Result<String, String> {
    ganbaru_peers::sync::server_join::sync_decode_server_qr(width, height, luma)
}

/// Recovers the vault an anchor server runs on this new device: proves the code, derives the
/// recovery admin key from `kit` in memory, enrolls this device as an admin through the server,
/// and copies the vault here. The server must name the kit's admin key before the signed
/// enrollment discloses it, and the copy opens only when its log names the kit through a key the
/// server answered. A copy that failed after the enrollment is repeated with a fresh code and the
/// same kit.
#[tauri::command]
pub async fn sync_recover_through_server(
    peers: State<'_, SyncServices>,
    code: String,
    kit: String,
) -> Result<ReceiveOutcome, String> {
    ganbaru_peers::sync::server_join::sync_recover_through_server(&peers, code, kit).await
}

/// Joins the vault an always-on server runs on this device, which needs no other device: proves
/// the code, asks the server to enroll this device as an admin, and copies the vault here. The
/// code is the trust: only a shell on the server prints it, and it pins the server's
/// certificate. The copy opens only when its log verifies under the charter the server answered
/// and enrolls this device with the keys it joined with. A copy that failed after the
/// enrollment, or a join the server holds for its anchor, is repeated with a fresh code.
#[tauri::command]
pub async fn sync_join_through_server(
    peers: State<'_, SyncServices>,
    code: String,
) -> Result<ReceiveOutcome, String> {
    ganbaru_peers::sync::server_join::sync_join_through_server(&peers, code).await
}
