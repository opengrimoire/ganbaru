//! The app's sync dialer: requests travel to the paired coordinator over the pinned LAN
//! connection, and to member listeners pinned to their enrolled certificates.

use crate::sync::lan::pairing::PairingManager;
use crate::sync::lan::protocol::ControlMessage;
use ganbaru_sync_replica::service::transport::{DialFuture, SyncDialer};

/// Dials through the LAN transport of the app.
pub(crate) struct AppDialer;

impl SyncDialer for AppDialer {
    fn coordinator<'a>(
        &'a self,
        manager: &'a PairingManager,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(crate::sync::lan::transport::sync_request(manager, message))
    }

    fn member<'a>(
        &'a self,
        manager: &'a PairingManager,
        endpoints: &'a [String],
        fingerprint: &'a str,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(crate::sync::lan::transport::member_sync_request(
            manager,
            endpoints,
            fingerprint,
            message,
        ))
    }
}
