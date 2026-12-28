//! The sync status, and the notices that it and applied rows send to the views.
//! The status itself is [`ganbaru_sync_replica::service::status`].

use crate::peers::PeersStore;
use crate::peers::host::PeersEvent;
pub(crate) use ganbaru_sync_replica::service::status::*;

pub(crate) fn emit_status(peers: &PeersStore, view: &SyncStatusView) {
    peers.emit(PeersEvent::SyncStatus(view));
}

/// Tells the views which tables replicated changes rewrote.
pub(crate) fn emit_applied(peers: &PeersStore, tables: &[String]) {
    if !tables.is_empty() {
        peers.emit(PeersEvent::RowsApplied(tables));
    }
}
