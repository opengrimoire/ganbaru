//! Reset sync state on the coordinator. Vaults that hold sync state the current build refuses,
//! or a person who wants to start the space over, clear the engine tables and this
//! installation's writer state of every space; the next pass founds a new personal space with a
//! new charter and republishes every current row. Every other device of the vault leaves sync and
//! pairs again, because it pinned the old charter. Shared spaces and other people's devices are
//! untouched: this device takes part in a shared space again once a member enrolls it again.

use crate::carry_forward;
use crate::outbox::Outbox;
use crate::peers::anchor_pin::AnchorPin;
use crate::peers::discovery_keys::DiscoveryKeys;
use crate::writer::{SpaceFiles, SyncFiles, WriterRecord, read_record, write_record};
use ganbaru_sync::local;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqliteConnection;

/// Drops the anchor's authorization high-water from the writer record, the first step of a
/// Reset. Founding refuses a space without a charter while the record names a high-water,
/// because that database was restored from before the space was founded; a Reset that crashes
/// after clearing the database must still found anew on the next pass. A crash before the
/// database is cleared leaves the old log without a high-water until the anchor sequences again.
pub fn forget_high_water(files: &SpaceFiles) -> Result<(), String> {
    let path = files.record_path();
    match read_record(&path) {
        Ok(Some(record)) if record.sequenced.is_some() => write_record(
            &path,
            &WriterRecord {
                sequenced: None,
                ..record
            },
        ),
        // An unreadable record is removed by the rest of the reset.
        Ok(_) | Err(_) => Ok(()),
    }
}

/// Refuses to found a new space while the writer record still names the high-water of a log:
/// the database lost its charter, to a backup from before the space was founded or to Reset
/// local data, and a new charter would leave every enrolled device refusing it. Restoring a
/// database that holds the log lets sync continue; only Reset sync state founds anew.
pub fn refuse_refounding(record: Option<&WriterRecord>) -> Result<(), String> {
    if record.is_some_and(|record| record.sequenced.is_some()) {
        return Err(
            "this vault's database no longer holds the sync space this device anchors; restore \
             a database copy that holds it, or use Reset sync state to start a new one and link \
             the other devices again"
                .to_string(),
        );
    }
    Ok(())
}

/// Clears every engine table of the vault database, keeping domain rows.
pub async fn reset_database(conn: &mut SqliteConnection) -> Result<(), String> {
    local::reset_sync_state(conn)
        .await
        .map_err(|error| format!("reset sync state: {error}"))
}

/// Removes this installation's writer state of a space: the proposal outbox, the anchor pin,
/// the discovery keys, a carry-forward bundle, and the writer record, which all belong to the
/// cleared chain. The outbox goes first so a crash part way never leaves proposals for the old
/// charter beside a fresh record; the anchor refuses such proposals anyway because they name
/// the old charter. The device key and the root secret stay, so the new charter names the same
/// device and admin keys, and the next writer derives at a fresh index. Run it after
/// [`reset_database`]: a crash between the two leaves a record whose writer the space lacks,
/// which the next pass replaces with a successor.
pub fn remove_installation_state(files: &SpaceFiles) -> Result<(), String> {
    Outbox::remove(&files.outbox_path())?;
    AnchorPin::remove(&files.anchor_path())?;
    DiscoveryKeys::remove(&files.discovery_keys_path())?;
    carry_forward::remove_bundle(files)?;
    let record_path = files.record_path();
    match std::fs::remove_file(&record_path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove sync writer record: {error}")),
    }
}

/// Removes this installation's writer state of every shared space it keeps files for, see
/// [`remove_installation_state`]. [`reset_database`] dropped those spaces with the rest of the
/// engine tables; their other members keep them, and the device and admin keys stay so a
/// later enrollment names this device again.
pub fn remove_shared_installation_state(files: &SyncFiles) -> Result<(), String> {
    let personal = SpaceId::personal(&files.vault_id);
    for space in files.stored_spaces()? {
        if space != personal {
            remove_installation_state(&files.space(&space))?;
        }
    }
    Ok(())
}
