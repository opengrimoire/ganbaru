//! Whether a vault lets its installation take a new device id. A device id derives from the TLS
//! certificate, so a lost TLS key means a new id, and every log that names the old one loses the
//! device. Only a vault whose logs no one else takes part in loses nothing: it founds its space
//! again under the new id.

use crate::writer::{
    SelectedHead, SequencedCheck, SyncFiles, WriterRecord, read_record, sequenced_check,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_sync::{Engine, local};
use ganbaru_sync_contracts::{SignedCertificate, SpaceId};
use sqlx::SqliteConnection;

/// The device id `record`'s writer is certified for.
fn certified_device(record: &WriterRecord) -> Result<String, String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(&record.certificate)
        .map_err(|_| "its writer certificate is unreadable".to_string())?;
    SignedCertificate::decode(&bytes)
        .map(|signed| signed.certificate.device_id)
        .map_err(|_| "its writer certificate is unreadable".to_string())
}

/// Whether this installation keeps a writer of any space under `files`. A vault that is gone
/// while its writers stay cannot tell what it took part in.
pub fn keeps_writers(files: &SyncFiles) -> Result<bool, String> {
    for space in files.stored_spaces()? {
        if keeps_writer_of(files, &space)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn keeps_writer_of(files: &SyncFiles, space: &SpaceId) -> Result<bool, String> {
    files
        .space(space)
        .record_path()
        .try_exists()
        .map_err(|error| format!("look for its writer: {error}"))
}

/// Allows a new device id for the installation that holds the vault in `conn`, with its sync
/// files `files`. The vault either takes part in no space, or only in its personal space, which
/// this installation's own writer anchors, with no other device or person, no server, and
/// nothing lost to a restored database. The error names what the new id would lose. It only
/// reads, so a read-only connection will do.
pub async fn release_identity(
    engine: &Engine,
    conn: &mut SqliteConnection,
    files: &SyncFiles,
) -> Result<(), String> {
    let vault_id = files.vault_id.as_str();
    let personal = SpaceId::personal(vault_id);
    let shared: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_spaces WHERE space_id <> ?")
        .bind(personal.as_bytes().as_slice())
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| format!("read sync spaces: {error}"))?;
    if shared > 0 {
        return Err("it takes part in a shared space".to_string());
    }
    for space in files.stored_spaces()? {
        if space != personal && keeps_writer_of(files, &space)? {
            return Err("it took part in a shared space".to_string());
        }
    }
    let record = read_record(&files.space(&personal).record_path())?;
    let charters: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sync_spaces WHERE charter IS NOT NULL")
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| format!("read sync charter: {error}"))?;
    let record = match (charters, record) {
        (0, None) => return Ok(()),
        (0, Some(_)) => return Err("its database no longer holds its sync space".to_string()),
        (_, None) => return Err("this installation keeps no writer of its space".to_string()),
        (_, Some(record)) => record,
    };
    let ctx = local::space_context(conn, vault_id)
        .await
        .map_err(|error| format!("read sync space: {error}"))?
        .ok_or_else(|| "its sync space has no person".to_string())?;
    let view = engine
        .authorization(conn, &ctx)
        .await
        .map_err(|error| format!("read sync authorization: {error}"))?
        .ok_or_else(|| "its sync space has no authorization log".to_string())?;
    let own = certified_device(&record)?;
    if view.anchor_device_id != own {
        return Err("another device anchors its sync space".to_string());
    }
    if view
        .devices
        .iter()
        .any(|device| device.device_id != own && device.removed_revision.is_none())
    {
        return Err("other devices are enrolled in its sync space".to_string());
    }
    let others: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sync_people WHERE is_owner = 0 AND removed_revision IS NULL",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| format!("read sync people: {error}"))?;
    if others > 0 {
        return Err("other people take part in its sync space".to_string());
    }
    if view.server.is_some() {
        return Err("its sync space uses a server".to_string());
    }
    if view.frozen_at.is_some() {
        return Err("its authorization log is contested".to_string());
    }
    let head = SelectedHead {
        charter: view.charter,
        epoch: view.epoch,
        revision: view.revision,
    };
    let recorded = record.sequenced.as_ref();
    if recorded.is_some_and(|entry| entry.charter() != Some(view.charter))
        || matches!(
            sequenced_check(recorded, head),
            SequencedCheck::Restored { .. }
        )
    {
        return Err("its database was restored behind its authorization log".to_string());
    }
    Ok(())
}

/// Whether the personal space of `files` is one this installation founded alone under a device
/// id other than `device_id`. No device can link or be admitted to it, because the anchor its
/// log names is gone, so it is founded again.
#[cfg(desktop)]
pub(super) async fn founded_under_replaced_id(
    engine: &Engine,
    conn: &mut SqliteConnection,
    files: &SyncFiles,
    device_id: &str,
) -> Result<bool, String> {
    let record = read_record(
        &files
            .space(&SpaceId::personal(&files.vault_id))
            .record_path(),
    )?;
    let Some(founder) = record
        .as_ref()
        .and_then(|record| certified_device(record).ok())
    else {
        return Ok(false);
    };
    Ok(founder != device_id && release_identity(engine, conn, files).await.is_ok())
}
