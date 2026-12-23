//! Which relay the anchor runs beside itself, read from the vault's authorization log.
//!
//! The log is the only authority. It is read at the start and after each change, so nothing here
//! repeats on a timer while the log can be read.

use super::host::AnchorHost;
use crate::companion::supervisor::Fingerprint;
use crate::companion::{Followed, Settings, Supervisor, VaultClaimant};
use ganbaru_sync::{AuthorizationView, local};
use ganbaru_sync_contracts::authorization::{Server, ServerMode};
use ganbaru_sync_contracts::{DeviceRole, SpaceId};
use ganbaru_sync_replica::relay::live_admin_keys;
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
    let Some(active) = host.activation()? else {
        return Ok(None);
    };
    let engine = host.engine()?;
    let pool = host.connect_for_sync().await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open the vault: {error}"))?;
    let read = async {
        let Some(ctx) = local::initialized_space_context(&mut conn, &active.vault_id).await? else {
            return Ok(None);
        };
        let Some(view) = engine.authorization(&mut conn, &ctx).await? else {
            return Ok(None);
        };
        let leaving = engine.pending_removal_devices(&mut conn, &ctx).await?;
        Ok(Some(followed(ctx.space, &view, &leaving, own)))
    };
    let read: Result<_, ganbaru_sync::SyncError> = read.await;
    read.map_err(|error| format!("read the authorization log: {error}"))
}

/// What the log in `view` says about the companion of the server with the certificate `own`,
/// while the devices in `leaving` wait for the new keys that complete their removal.
fn followed(
    space: SpaceId,
    view: &AuthorizationView,
    leaving: &[String],
    own: Fingerprint,
) -> Followed {
    let mut admins = BTreeSet::new();
    if view.frozen_at.is_none() && view.closed_revision.is_none() {
        admins = live_admin_keys(view);
        for device in &view.devices {
            if let DeviceRole::Admin(key) = device.role
                && leaving.contains(&device.device_id)
            {
                admins.remove(&key);
            }
        }
    }
    Followed {
        claimant: VaultClaimant::within_limit(space, admins),
        named: view.server.as_ref().and_then(|server| named(server, own)),
    }
}

/// The companion the log names, when the server it names is this one.
fn named(server: &Server, own: Fingerprint) -> Option<Fingerprint> {
    let companion = server.companion.as_ref()?;
    (server.mode == ServerMode::Anchor && server.certificate_fingerprint == own)
        .then_some(companion.certificate_fingerprint)
}
