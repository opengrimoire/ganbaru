//! Commands for the server that relays or anchors the vault.

use ganbaru_peers::SyncServices;
#[cfg(desktop)]
use ganbaru_peers::sync::server::SyncServerAdded;
use ganbaru_peers::sync::server::SyncServerError;
#[cfg(desktop)]
use ganbaru_peers::sync::server::SyncServerRemoval;
use ganbaru_peers::sync::server::SyncServerView;
use tauri::State;

/// On a live admin desktop, adds the server a pasted setup code names to the active vault.
/// `take_anchor` asks an anchor server to take the anchor once it can; a relay ignores it.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_add_server(
    peers: State<'_, SyncServices>,
    code: String,
    take_anchor: bool,
) -> Result<SyncServerAdded, SyncServerError> {
    ganbaru_peers::sync::server::sync_add_server(&peers, code, take_anchor).await
}

/// On a live admin desktop, proposes removing the space's server configuration, then asks a
/// relay to drop the space and everything it stores for it. The relay removal is best effort:
/// an unreachable relay keeps its copy of the sealed records, which it cannot open. An anchor
/// server that anchors the vault is refused until another device takes the anchor; once
/// removed from the configuration it stays enrolled until it is removed from the device list.
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_remove_server(
    peers: State<'_, SyncServices>,
) -> Result<SyncServerRemoval, SyncServerError> {
    ganbaru_peers::sync::server::sync_remove_server(&peers).await
}

/// The server the active vault's space names, with a probe of a relay, or `None` before the
/// vault joined a sync space or while it names no server.
#[tauri::command]
pub async fn sync_server_status(
    peers: State<'_, SyncServices>,
) -> Result<Option<SyncServerView>, SyncServerError> {
    ganbaru_peers::sync::server::sync_server_status(&peers).await
}

/// Whether the active vault's server is a full copy that also delivers to other people. Reads
/// only local state.
#[tauri::command]
pub async fn sync_server_delivers(peers: State<'_, SyncServices>) -> Result<bool, SyncServerError> {
    ganbaru_peers::sync::server::sync_server_delivers(&peers).await
}
