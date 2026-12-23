//! Which relay the anchor runs beside itself, read from the vault's authorization log.
//!
//! The log is the only authority. It is read at the start and after each change, so nothing here
//! repeats on a timer while the log can be read.

use super::host::AnchorHost;
use crate::companion::supervisor::Fingerprint;
use crate::companion::{Followed, Reason, Settings, Supervisor, VaultClaimant};
use ganbaru_sync::{AuthorizationView, local};
use ganbaru_sync_contracts::authorization::{Server, ServerMode};
use ganbaru_sync_contracts::{AdminPublicKey, DeviceRole, SpaceId};
use ganbaru_sync_network::protocol::anchor::{CompanionOutcome, CompanionReason};
use ganbaru_sync_replica::peers::admission::fingerprint_hex;
use ganbaru_sync_replica::service::SyncHost;
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

/// The wait before a log that could not be read is read again.
const READ_AGAIN: Duration = Duration::from_secs(30);

/// The program that becomes the companion and where it listens.
#[derive(Clone, Debug)]
pub(super) struct Launch {
    pub listen: SocketAddr,
    pub program: PathBuf,
    pub arguments: Vec<String>,
}

impl Launch {
    /// The running server binary as the companion on `listen`.
    pub(super) fn own(listen: SocketAddr) -> Self {
        Self {
            listen,
            program: crate::companion::spawn::own_program().to_path_buf(),
            arguments: vec![crate::companion::COMMAND.to_string()],
        }
    }

    pub(super) fn settings(self, host: &AnchorHost) -> Settings {
        let paths = host.paths();
        Settings {
            data_dir: paths.root().to_path_buf(),
            folder: paths.companion(),
            listen: self.listen,
            program: self.program,
            arguments: self.arguments,
        }
    }
}

/// Runs the companion on trial for an admin device that wants to turn it on.
#[derive(Clone)]
pub(super) struct Trials {
    pub host: AnchorHost,
    pub supervisor: Supervisor,
    pub port: u16,
}

impl Trials {
    /// Starts a trial for the enrolled device `device_id`, or answers `None` when it is no admin
    /// device that may act now.
    pub(super) async fn start(&self, device_id: &str) -> Result<Option<CompanionOutcome>, String> {
        let is_admin = read_authorization(&self.host, |_, view, leaving| {
            acting_admins(view, leaving).any(|(admin, _)| admin == device_id)
        })
        .await?;
        if is_admin != Some(true) {
            return Ok(None);
        }
        Ok(Some(match self.supervisor.try_out().await {
            Ok(fingerprint) => CompanionOutcome::Serves {
                port: self.port,
                certificate_fingerprint: fingerprint_hex(&fingerprint),
            },
            Err(reason) => CompanionOutcome::Refused {
                reason: wire_reason(reason),
            },
        }))
    }
}

fn wire_reason(reason: Reason) -> CompanionReason {
    match reason {
        Reason::Unsupported => CompanionReason::Unsupported,
        Reason::PortTaken => CompanionReason::PortTaken,
        Reason::NoSpace => CompanionReason::NoSpace,
        Reason::WrongIdentity => CompanionReason::WrongIdentity,
        Reason::Failed => CompanionReason::Failed,
    }
}

/// Keeps the companion as the log of the vault says. `own` is the certificate of this server.
pub(super) async fn follow_log(host: &AnchorHost, own: Fingerprint, supervisor: &Supervisor) {
    let mut last = None;
    loop {
        match read_log(host, own).await {
            // Nobody can use a companion before the server runs a vault.
            Ok(None) => host.wait_for_authorization().await,
            Ok(Some(followed)) => {
                last = Some(followed.clone());
                supervisor.follow(followed).await;
                host.wait_for_authorization().await;
            }
            Err(error) => {
                eprintln!("read who may use the companion: {error}");
                if let Some(followed) = last.take() {
                    supervisor.follow(with_no_admins(followed)).await;
                }
                tokio::select! {
                    () = host.wait_for_authorization() => {}
                    () = tokio::time::sleep(READ_AGAIN) => {}
                }
            }
        }
    }
}

/// What already runs goes on, and nothing new can be added.
fn with_no_admins(followed: Followed) -> Followed {
    Followed {
        claimant: VaultClaimant::within_limit(followed.claimant.space(), BTreeSet::new()),
        ..followed
    }
}

async fn read_log(host: &AnchorHost, own: Fingerprint) -> Result<Option<Followed>, String> {
    read_authorization(host, |space, view, leaving| {
        followed(space, view, leaving, own)
    })
    .await
}

/// What `read` finds in the authorization log of the vault and the devices that wait for the new
/// keys that complete their removal, or `None` before the server runs a vault.
async fn read_authorization<T>(
    host: &AnchorHost,
    read: impl FnOnce(SpaceId, &AuthorizationView, &[String]) -> T,
) -> Result<Option<T>, String> {
    let Some(active) = host.activation()? else {
        return Ok(None);
    };
    let engine = host.engine()?;
    let pool = host.connect_for_sync().await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open the vault: {error}"))?;
    let found = async {
        let Some(ctx) = local::initialized_space_context(&mut conn, &active.vault_id).await? else {
            return Ok(None);
        };
        let Some(view) = engine.authorization(&mut conn, &ctx).await? else {
            return Ok(None);
        };
        let leaving = engine.pending_removal_devices(&mut conn, &ctx).await?;
        Ok(Some(read(ctx.space, &view, &leaving)))
    };
    let found: Result<_, ganbaru_sync::SyncError> = found.await;
    found.map_err(|error| format!("read the authorization log: {error}"))
}

/// The admin devices that may act for the vault now, with their keys: none while the log is
/// frozen or closed, and never a device in `leaving`.
fn acting_admins<'v>(
    view: &'v AuthorizationView,
    leaving: &'v [String],
) -> impl Iterator<Item = (&'v str, AdminPublicKey)> {
    let acts = view.frozen_at.is_none() && view.closed_revision.is_none();
    view.devices
        .iter()
        .filter(move |device| {
            acts && device.removed_revision.is_none() && !leaving.contains(&device.device_id)
        })
        .filter_map(|device| match device.role {
            DeviceRole::Admin(key) => Some((device.device_id.as_str(), key)),
            DeviceRole::Member => None,
        })
}

/// What the log in `view` says about the companion of the server with the certificate `own`,
/// while the devices in `leaving` wait for the new keys that complete their removal.
fn followed(
    space: SpaceId,
    view: &AuthorizationView,
    leaving: &[String],
    own: Fingerprint,
) -> Followed {
    let admins = acting_admins(view, leaving).map(|(_, key)| key);
    Followed {
        claimant: VaultClaimant::within_limit(space, admins.collect()),
        named: view.server.as_ref().and_then(|server| named(server, own)),
    }
}

/// The companion the log names, when the server it names is this one.
fn named(server: &Server, own: Fingerprint) -> Option<Fingerprint> {
    let companion = server.companion.as_ref()?;
    (server.mode == ServerMode::Anchor && server.certificate_fingerprint == own)
        .then_some(companion.certificate_fingerprint)
}
