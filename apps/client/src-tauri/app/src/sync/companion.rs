//! Delivery to other people by the full copy of the active vault, turned on and off from an admin
//! desktop. The anchor server then runs a companion relay beside itself, and the log names it.

use super::authority;
use super::commands::run_authority;
use super::server::{SyncServerError, admin_context};
use super::service::{AuthorityAction, RELAY_LOOPBACK, SyncRuntime};
use crate::sync::lan::pairing::PairingManager;
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{Server, ServerMode};
use ganbaru_sync_network::protocol::anchor::CompanionReason;
use ganbaru_sync_replica::companion_setup::{CompanionSetupError, PublicAddress, try_companion};
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime, State};

/// How long a call waits for the anchor to sequence the change before it answers that it waits.
const LOG_WAIT: Duration = Duration::from_secs(20);
const LOG_POLL: Duration = Duration::from_millis(500);

/// Why delivery could not be turned on or off. The interface shows each code as localized text;
/// details stay in the log.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum SyncCompanionError {
    /// The text is no address another person could reach.
    InvalidAddress,
    /// The active vault does not sync.
    NotSyncing,
    /// This device is no live admin of the vault.
    NotAdmin,
    /// The vault names no server with a full copy, or another one than when the call started.
    NoServer,
    /// This device could not reach the server.
    ServerUnreachable,
    /// The server speaks an older protocol than this device.
    ServerNeedsUpdate,
    /// The server speaks a newer protocol than this device.
    DeviceNeedsUpdate,
    /// The server did not start the companion.
    Refused { reason: CompanionReason },
    /// The name in the address could not be resolved.
    AddressUnknown,
    /// Nothing answers at the address.
    AddressClosed,
    /// Something else answers at the address.
    AddressOfAnother,
    /// A local fault on this device.
    Failed,
}

impl From<String> for SyncCompanionError {
    fn from(detail: String) -> Self {
        eprintln!("sync companion: {detail}");
        Self::Failed
    }
}

impl From<SyncServerError> for SyncCompanionError {
    fn from(error: SyncServerError) -> Self {
        match error {
            SyncServerError::NotSyncing => Self::NotSyncing,
            SyncServerError::NotAdmin => Self::NotAdmin,
            SyncServerError::NoServer => Self::NoServer,
            other => format!("{other:?}").into(),
        }
    }
}

impl From<CompanionSetupError> for SyncCompanionError {
    fn from(error: CompanionSetupError) -> Self {
        eprintln!("sync companion: {error:?}");
        match error {
            CompanionSetupError::NotAdmin => Self::NotAdmin,
            CompanionSetupError::ServerNeedsUpdate => Self::ServerNeedsUpdate,
            CompanionSetupError::DeviceNeedsUpdate => Self::DeviceNeedsUpdate,
            CompanionSetupError::ServerUnreachable(_) => Self::ServerUnreachable,
            CompanionSetupError::Refused(reason) => Self::Refused { reason },
            CompanionSetupError::AddressUnknown(_) => Self::AddressUnknown,
            CompanionSetupError::AddressClosed(_) => Self::AddressClosed,
            CompanionSetupError::AddressOfAnother(_) => Self::AddressOfAnother,
            CompanionSetupError::Other(_) => Self::Failed,
        }
    }
}

/// How far a change of the log came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncCompanionStep {
    /// The log holds the change.
    Done,
    /// The change waits for the main device of the vault.
    WaitingForAnchor,
}

/// What turning delivery on did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCompanionOn {
    pub step: SyncCompanionStep,
    /// Whether the address answered from here. A home router often hides it from inside.
    pub address_answered: bool,
}

/// The full copy the log names, without what runs beside it.
fn full_copy(view: &AuthorizationView) -> Result<&Server, SyncCompanionError> {
    view.server
        .as_ref()
        .filter(|server| server.mode == ServerMode::Anchor)
        .ok_or(SyncCompanionError::NoServer)
}

/// Proposes `server` and waits until the log names exactly it.
async fn propose<R: Runtime>(
    app: &AppHandle<R>,
    runtime: &SyncRuntime,
    server: Server,
) -> Result<SyncCompanionStep, SyncCompanionError> {
    run_authority(runtime, AuthorityAction::SetServer(Some(server.clone()))).await?;
    let deadline = tokio::time::Instant::now() + LOG_WAIT;
    loop {
        runtime.sync_now();
        tokio::time::sleep(LOG_POLL).await;
        let view = authority::authorization(app).await?;
        if view.is_some_and(|view| view.server.as_ref() == Some(&server)) {
            return Ok(SyncCompanionStep::Done);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(SyncCompanionStep::WaitingForAnchor);
        }
    }
}

/// The host of the full copy when this desktop can turn delivery on there, `None` otherwise.
/// Reads only local state.
#[tauri::command]
pub async fn sync_companion_available<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<String>, SyncCompanionError> {
    let view = match admin_context(&app).await {
        Ok((view, _)) => view,
        Err(SyncServerError::NotSyncing | SyncServerError::NotAdmin) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(full_copy(&view)
        .ok()
        .filter(|server| server.companion.is_none())
        .and_then(host))
}

/// The host of the first address of `server`.
fn host(server: &Server) -> Option<String> {
    let (host, _) = server.endpoints.first()?.rsplit_once(':')?;
    Some(host.to_string())
}

/// On a live admin desktop, makes the full copy deliver to other people at `address`. The server
/// starts its companion on trial, this device checks the address, and only then the log names it,
/// so a failure leaves nothing on. Repeat the call after `WaitingForAnchor` or a failure.
#[tauri::command]
pub async fn sync_turn_on_companion<R: Runtime>(
    app: AppHandle<R>,
    runtime: State<'_, SyncRuntime>,
    address: String,
) -> Result<SyncCompanionOn, SyncCompanionError> {
    let address = PublicAddress::parse(&address).ok_or(SyncCompanionError::InvalidAddress)?;
    let (view, _) = admin_context(&app).await?;
    let asked = full_copy(&view)?.clone();
    let manager = app.state::<PairingManager>().inner().clone();
    let offer = try_companion(&manager, &asked, &address, RELAY_LOOPBACK).await?;
    // The check can take a while, so the log may name something else by now.
    let (view, _) = admin_context(&app).await?;
    let current = full_copy(&view)?;
    if !current.same_server(&asked) {
        return Err(SyncCompanionError::NoServer);
    }
    let step = if *current == offer.server {
        SyncCompanionStep::Done
    } else {
        propose(&app, &runtime, offer.server).await?
    };
    Ok(SyncCompanionOn {
        step,
        address_answered: offer.address_answered,
    })
}

/// On a live admin desktop, stops the delivery to other people. The server keeps what it holds
/// for them, so turning it on again resumes every share.
#[tauri::command]
pub async fn sync_turn_off_companion<R: Runtime>(
    app: AppHandle<R>,
    runtime: State<'_, SyncRuntime>,
) -> Result<SyncCompanionStep, SyncCompanionError> {
    let (view, _) = admin_context(&app).await?;
    let current = full_copy(&view)?;
    if current.companion.is_none() {
        return Ok(SyncCompanionStep::Done);
    }
    let server = Server {
        companion: None,
        ..current.clone()
    };
    propose(&app, &runtime, server).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_reach_the_frontend_as_codes() {
        let wire = |error: SyncCompanionError| serde_json::to_value(error).unwrap();
        assert_eq!(
            wire(CompanionSetupError::Refused(CompanionReason::PortTaken).into()),
            serde_json::json!({ "code": "refused", "reason": "portTaken" })
        );
        assert_eq!(
            wire(CompanionSetupError::AddressClosed("no answer".to_string()).into()),
            serde_json::json!({ "code": "addressClosed" })
        );
        assert_eq!(
            wire(SyncServerError::NotAdmin.into()),
            serde_json::json!({ "code": "notAdmin" })
        );
        assert_eq!(
            wire(SyncServerError::NoKeys.into()),
            serde_json::json!({ "code": "failed" })
        );
        let on = SyncCompanionOn {
            step: SyncCompanionStep::WaitingForAnchor,
            address_answered: false,
        };
        assert_eq!(
            serde_json::to_value(on).unwrap(),
            serde_json::json!({ "step": "waitingForAnchor", "addressAnswered": false })
        );
    }

    #[test]
    fn the_host_of_a_server_keeps_ipv6_brackets() {
        let server = |endpoints: &[&str]| Server {
            mode: ServerMode::Anchor,
            endpoints: endpoints.iter().map(ToString::to_string).collect(),
            certificate_fingerprint: [1; 32],
            companion: None,
        };
        let first = server(&["home.example:43823", "192.168.1.9:43823"]);
        assert_eq!(host(&first).as_deref(), Some("home.example"));
        assert_eq!(
            host(&server(&["[fd00::1]:43823"])).as_deref(),
            Some("[fd00::1]")
        );
        assert_eq!(host(&server(&[])), None);
    }
}
