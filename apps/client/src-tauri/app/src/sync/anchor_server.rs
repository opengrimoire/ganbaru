//! Adding an always-on anchor server to the active vault from an admin desktop. Joining the vault
//! such a server runs and recovering through it live in [`super::server_join`].
//!
//! A server dials nobody, so the flow runs in reverse over a setup conversation this device opens
//! with the code the operator printed. No admin key or person key leaves this device.

use super::authority;
use super::commands::run_authority;
use super::host::{AppHost, SyncHost};
use super::server::{SyncServerAdded, SyncServerError, admin_context};
use super::server_join::open;
use super::service::{AuthorityAction, SyncRuntime};
use crate::sync::lan::pairing::{PairingManager, PinnedCharter, random_token};
use crate::sync::lan::protocol::encode_sync_charter;
use crate::sync::lan::snapshot::{archive_active_vault, bundle_metadata};
use crate::vault::quiescence::begin_snapshot_quiescence;
use ganbaru_sync::{AuthorizationView, Engine, EnrolledDevice, local};
use ganbaru_sync_contracts::authorization::Server;
use ganbaru_sync_contracts::{DeviceKind, DeviceRole};
use ganbaru_sync_network::protocol::anchor::{AnchorSetupCode, AnchorSpace};
use ganbaru_sync_replica::service::ServerEnrollment;
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};

/// How long a call waits for the anchor to sequence the enrollment before it hands back to the
/// caller, which repeats the call with the same code.
const ENROLLMENT_WAIT: Duration = Duration::from_secs(20);
const ENROLLMENT_POLL: Duration = Duration::from_millis(500);

/// Whether the selected log enrolls the server of `enrollment` and names it in the configuration.
fn is_enrolled(view: &AuthorizationView, enrollment: &ServerEnrollment) -> bool {
    names_server(&view.devices, view.server.as_ref(), enrollment)
}

fn names_server(
    devices: &[EnrolledDevice],
    server: Option<&Server>,
    enrollment: &ServerEnrollment,
) -> bool {
    let live = devices.iter().any(|device| {
        device.device_id == enrollment.device_id
            && device.removed_revision.is_none()
            && device.device_key == enrollment.device_key
            && device.kind == DeviceKind::Server
            && device.role == DeviceRole::Admin(enrollment.admin_key)
    });
    live && server.is_some_and(|server| server.same_server(&enrollment.server))
}

async fn wait_for_enrollment<R: Runtime>(
    app: &AppHandle<R>,
    runtime: &SyncRuntime,
    enrollment: &ServerEnrollment,
) -> Result<bool, String> {
    let deadline = tokio::time::Instant::now() + ENROLLMENT_WAIT;
    loop {
        runtime.sync_now();
        tokio::time::sleep(ENROLLMENT_POLL).await;
        let view = authority::authorization(app).await?;
        if view.is_some_and(|view| is_enrolled(&view, enrollment)) {
            return Ok(true);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

/// The charter of the active vault as a receiver pins it.
async fn pinned_charter<R: Runtime>(
    app: &AppHandle<R>,
    vault_id: &str,
) -> Result<PinnedCharter, String> {
    let pool = crate::db::connect_active_vault_for_sync(app).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("acquire sync connection: {error}"))?;
    let ctx = local::space_context(&mut conn, vault_id)
        .await
        .map_err(|error| format!("read sync space: {error}"))?
        .ok_or_else(|| "this vault has no sync space".to_string())?;
    let charter = Engine::vault()
        .charter(&mut conn, &ctx)
        .await
        .map_err(|error| format!("read sync charter: {error}"))?
        .ok_or_else(|| "this vault has no sync charter".to_string())?;
    Ok(PinnedCharter {
        charter: encode_sync_charter(&charter),
        person_key: ctx.person_key.to_text(),
    })
}

/// Uploads the snapshot at `archive` over a fresh setup conversation.
async fn upload_archive<R: Runtime>(
    app: &AppHandle<R>,
    code: &AnchorSetupCode,
    upload: SnapshotUpload<'_>,
) -> Result<(), SyncServerError> {
    let SnapshotUpload {
        vault_id,
        device_id,
        transfer_id,
        archive,
        charter,
        take_anchor,
    } = upload;
    let metadata = bundle_metadata(app, vault_id.to_string(), device_id, transfer_id, archive)?;
    open(app, code, Some(vault_id))
        .await?
        .upload(metadata, archive, charter, take_anchor)
        .await?;
    Ok(())
}

/// What an upload carries.
struct SnapshotUpload<'a> {
    vault_id: &'a str,
    device_id: String,
    transfer_id: String,
    archive: &'a Path,
    charter: PinnedCharter,
    take_anchor: bool,
}

/// Prepares a snapshot of the active vault as a enrolling device would receive it and uploads it.
async fn upload_snapshot<R: Runtime>(
    app: &AppHandle<R>,
    code: &AnchorSetupCode,
    vault_id: &str,
    take_anchor: bool,
) -> Result<(), SyncServerError> {
    let pairing = app.state::<PairingManager>().inner().clone();
    let charter = pinned_charter(app, vault_id).await?;
    let transfer_id = random_token("transfer")?;
    let quiescence = begin_snapshot_quiescence(app).await?;
    let archived = archive_active_vault(app, &pairing, &transfer_id).await;
    drop(quiescence);
    let archive = archived?;
    let upload = SnapshotUpload {
        vault_id,
        device_id: pairing.device_id()?,
        transfer_id,
        archive: &archive,
        charter,
        take_anchor,
    };
    let uploaded = upload_archive(app, code, upload).await;
    if let Err(error) = std::fs::remove_file(&archive) {
        eprintln!("sync: remove the uploaded snapshot: {error}");
    }
    uploaded
}

/// Adds the server behind `code` to the active vault: proves the code, proposes the server's
/// enrollment as an admin and its configuration, and uploads a snapshot it activates. With
/// `take_anchor`, the server takes the anchor once it can. A server that already runs another
/// vault is refused before anything is written to the log. The code stays valid until it
/// expires, the server activates, or a newer code replaces it, and only for the first vault a
/// device proves it for, so a caller answered `WaitingForAnchor` repeats the call with it or a new
/// one.
pub(super) async fn add_anchor_server<R: Runtime>(
    app: &AppHandle<R>,
    runtime: &SyncRuntime,
    code: &AnchorSetupCode,
    take_anchor: bool,
) -> Result<SyncServerAdded, SyncServerError> {
    let (view, _) = admin_context(app).await?;
    let vault_id = AppHost::of(app).active_vault_id()?;
    let connection = open(app, code, Some(&vault_id)).await?;
    let identity = connection.identity().clone();
    drop(connection);
    let local = pinned_charter(app, &vault_id).await?;
    ensure_same_space(identity.space.as_ref(), &vault_id, &local)?;
    let enrollment = identity.enrollment;
    if view
        .server
        .as_ref()
        .is_some_and(|server| !server.same_server(&enrollment.server))
    {
        return Err(SyncServerError::ServerExists);
    }
    if !is_enrolled(&view, &enrollment) {
        run_authority(runtime, AuthorityAction::EnrollServer(enrollment.clone())).await?;
        if !wait_for_enrollment(app, runtime, &enrollment).await? {
            return Ok(SyncServerAdded::WaitingForAnchor);
        }
    }
    upload_snapshot(app, code, &vault_id, take_anchor).await?;
    Ok(SyncServerAdded::Active)
}

/// Refuses a server that already runs a vault other than the one this device pins as
/// `vault_id` with `local`, before anything is written to the log.
fn ensure_same_space(
    space: Option<&AnchorSpace>,
    vault_id: &str,
    local: &PinnedCharter,
) -> Result<(), SyncServerError> {
    match space {
        Some(space)
            if space.vault_id != vault_id
                || space.charter != local.charter
                || space.person_key != local.person_key =>
        {
            Err(SyncServerError::ServerRunsAnotherVault)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync_contracts::{
        AdminKeyPair, AdminPublicKey, Companion, DeviceKeyPair, ServerMode,
    };
    use ganbaru_sync_network::protocol::encode_sync_admin_key;

    fn admin(seed: u8) -> AdminPublicKey {
        AdminKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
    }

    const VAULT_ID: &str = "vault-local";

    #[test]
    fn a_server_that_runs_a_companion_is_still_the_one_the_code_names() {
        let enrollment = ServerEnrollment {
            device_id: "device-server".to_string(),
            device_key: DeviceKeyPair::from_seed(&[7; 32]).unwrap().public_key(),
            label: "Server".to_string(),
            admin_key: admin(8),
            server: Server {
                mode: ServerMode::Anchor,
                endpoints: vec!["192.0.2.1:43823".to_string()],
                certificate_fingerprint: [1; 32],
                companion: None,
            },
        };
        let device = EnrolledDevice {
            device_id: enrollment.device_id.clone(),
            device_key: enrollment.device_key,
            tls_fingerprint: enrollment.server.certificate_fingerprint,
            label: None,
            kind: DeviceKind::Server,
            role: DeviceRole::Admin(enrollment.admin_key),
            enrolled_revision: 2,
            removed_revision: None,
            held: false,
            encryption_key: None,
        };
        let named = Server {
            companion: Some(Companion {
                endpoints: vec!["share.example.org:43824".to_string()],
                certificate_fingerprint: [2; 32],
                port: 43824,
            }),
            ..enrollment.server.clone()
        };
        assert!(names_server(&[device], Some(&named), &enrollment));
    }

    fn local() -> PinnedCharter {
        PinnedCharter {
            charter: "charter-local".to_string(),
            person_key: "person-local".to_string(),
        }
    }

    fn space(vault_id: &str, charter: &str, person_key: &str) -> AnchorSpace {
        AnchorSpace {
            vault_id: vault_id.to_string(),
            charter: charter.to_string(),
            person_key: person_key.to_string(),
            kit_admin_key: encode_sync_admin_key(&admin(32)),
            recovery_admin_key: encode_sync_admin_key(&admin(33)),
        }
    }

    #[test]
    fn add_anchor_server_refuses_a_server_running_another_vault() {
        let local = local();
        assert_eq!(ensure_same_space(None, VAULT_ID, &local), Ok(()));
        let own = space(VAULT_ID, &local.charter, &local.person_key);
        assert_eq!(ensure_same_space(Some(&own), VAULT_ID, &local), Ok(()));
        for foreign in [
            space("vault-other", &local.charter, &local.person_key),
            space(VAULT_ID, "charter-forged", &local.person_key),
            space(VAULT_ID, &local.charter, "person-forged"),
        ] {
            assert_eq!(
                ensure_same_space(Some(&foreign), VAULT_ID, &local),
                Err(SyncServerError::ServerRunsAnotherVault)
            );
        }
    }
}
