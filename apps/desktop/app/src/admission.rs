//! Which vault this app may open.
//!
//! The app is a prototype, so it opens only vaults that the measurement seeder made. The refusal
//! comes before any service can write to the folder.

use ganbaru_vault::vault_lock::{VaultLockError, process_vault_lock};
use ganbaru_vault::{
    canonical_vault_path, database_path, make_directory_private, path_to_string,
    refuse_lost_database, update_app_state_in, vault_info_from_path,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection};
use std::fs::{File, TryLockError};
use std::path::Path;

/// The id of every vault that the measurement seeder makes.
pub const MEASUREMENT_VAULT_ID: &str = "vault-seeded-measurement";

/// File in the config folder that keeps a second copy of this app away from its device state.
const INSTANCE_LOCK_FILE: &str = "instance.lock";

/// Why the app does not open a vault.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Another copy of this app uses the same config folder.
    AlreadyRunning,
    /// The folder holds no readable vault.
    NotAVault(String),
    /// The vault was not made by the measurement seeder.
    NotAMeasurementVault { vault_id: String },
    /// The vault belongs to several devices.
    EnrolledInSync,
    /// Another process has the vault open.
    OpenElsewhere,
    /// A file operation failed.
    Failed(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => formatter.write_str("This app is already running."),
            Self::NotAVault(reason) => {
                write!(formatter, "This folder is not a Ganbaru vault: {reason}")
            }
            Self::NotAMeasurementVault { vault_id } => write!(
                formatter,
                "This app opens only seeded measurement vaults, and this vault is \"{vault_id}\"."
            ),
            Self::EnrolledInSync => formatter.write_str(
                "This vault syncs with other devices, and this app opens only vaults that do not sync.",
            ),
            Self::OpenElsewhere => {
                formatter.write_str("This vault is open in another Ganbaru app.")
            }
            Self::Failed(reason) => write!(formatter, "The vault was not opened: {reason}"),
        }
    }
}

/// An open measurement vault. The app keeps it until every service has stopped.
#[derive(Debug)]
pub struct AdmittedVault {
    _instance: File,
}

/// Checks the vault at `path`, locks it for this process, and makes it the active vault of the
/// config folder `config_dir`.
///
/// # Errors
///
/// Fails when the vault must not be opened. The vault is unchanged then, and not locked.
pub async fn admit(config_dir: &Path, path: &Path) -> Result<AdmittedVault, Refusal> {
    make_directory_private(config_dir).map_err(Refusal::Failed)?;
    let instance = lock_instance(config_dir)?;
    let root = canonical_vault_path(path.to_path_buf()).map_err(Refusal::NotAVault)?;
    let info = vault_info_from_path(&root).map_err(Refusal::NotAVault)?;
    if info.vault_id != MEASUREMENT_VAULT_ID {
        return Err(Refusal::NotAMeasurementVault {
            vault_id: info.vault_id,
        });
    }
    refuse_lost_database(&root).map_err(Refusal::Failed)?;
    process_vault_lock()
        .acquire(&root)
        .map_err(|error| match error {
            VaultLockError::OpenElsewhere => Refusal::OpenElsewhere,
            VaultLockError::Io(reason) => Refusal::Failed(reason),
        })?;
    if let Err(refusal) = activate(config_dir, &root).await {
        process_vault_lock().release();
        return Err(refusal);
    }
    Ok(AdmittedVault {
        _instance: instance,
    })
}

async fn activate(config_dir: &Path, root: &Path) -> Result<(), Refusal> {
    refuse_enrolled(&database_path(root)).await?;
    let active = path_to_string(root, "Ganbaru folder").map_err(Refusal::Failed)?;
    update_app_state_in(config_dir, |state| {
        state.active_vault_path = Some(active);
        Ok(())
    })
    .map_err(Refusal::Failed)
}

/// Takes the lock of `config_dir` for as long as the returned file is open.
fn lock_instance(config_dir: &Path) -> Result<File, Refusal> {
    let failed = |error: std::io::Error| Refusal::Failed(format!("lock the app folder: {error}"));
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(config_dir.join(INSTANCE_LOCK_FILE))
        .map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Refusal::AlreadyRunning),
        Err(TryLockError::Error(error)) => Err(failed(error)),
    }
}

/// Refuses a vault whose authorization log names more devices than one, without a write to its
/// database.
async fn refuse_enrolled(database: &Path) -> Result<(), Refusal> {
    let failed = |error: sqlx::Error| Refusal::Failed(format!("read the sync devices: {error}"));
    let mut connection = SqliteConnectOptions::new()
        .filename(database)
        .read_only(true)
        .connect()
        .await
        .map_err(failed)?;
    let devices = enrolled_devices(&mut connection).await;
    connection.close().await.map_err(failed)?;
    if devices.map_err(failed)? > 1 {
        return Err(Refusal::EnrolledInSync);
    }
    Ok(())
}

async fn enrolled_devices(connection: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    let has_schema: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sync_devices')",
    )
    .fetch_one(&mut *connection)
    .await?;
    if !has_schema {
        return Ok(0);
    }
    sqlx::query_scalar("SELECT COUNT(DISTINCT device_id) FROM sync_devices")
        .fetch_one(connection)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDevice;
    use ganbaru_vault::vault_lock::{VAULT_LOCK_FILE, VaultLockStatus};

    async fn add_devices(vault: &Path, count: i64) {
        let mut connection = SqliteConnectOptions::new()
            .filename(database_path(vault))
            .connect()
            .await
            .expect("open the database");
        sqlx::query("CREATE TABLE sync_devices (space_id BLOB NOT NULL, device_id TEXT NOT NULL)")
            .execute(&mut connection)
            .await
            .expect("make the device table");
        for device in 0..count {
            sqlx::query("INSERT INTO sync_devices (space_id, device_id) VALUES (x'01', ?)")
                .bind(format!("device-{device}"))
                .execute(&mut connection)
                .await
                .expect("add a device");
        }
        connection.close().await.expect("close the database");
    }

    async fn refusal(device: &TestDevice, vault: &Path) -> Refusal {
        let refusal = admit(&device.folders.config, vault)
            .await
            .expect_err("the vault must be refused");
        assert_eq!(process_vault_lock().status(), VaultLockStatus::NotHeld);
        refusal
    }

    #[tokio::test]
    async fn a_measurement_vault_is_locked_until_it_is_released() {
        let device = TestDevice::new();
        add_devices(&device.vault, 1).await;
        let vault = admit(&device.folders.config, &device.vault)
            .await
            .expect("admit the vault");
        let root = canonical_vault_path(device.vault.clone()).expect("find the vault");
        assert!(process_vault_lock().holds(&root));
        drop(vault);
        process_vault_lock().release();
    }

    #[tokio::test]
    async fn a_vault_with_another_id_is_refused_and_stays_unchanged() {
        let device = TestDevice::with_vault_id("vault-of-a-person");
        let names = || {
            let mut names: Vec<_> = std::fs::read_dir(&device.vault)
                .expect("read the vault folder")
                .map(|entry| entry.expect("a folder entry").file_name())
                .collect();
            names.sort();
            names
        };
        let before = names();
        assert_eq!(
            refusal(&device, &device.vault).await,
            Refusal::NotAMeasurementVault {
                vault_id: "vault-of-a-person".to_owned()
            }
        );
        assert_eq!(names(), before);
    }

    #[tokio::test]
    async fn a_folder_without_a_vault_is_refused() {
        let device = TestDevice::new();
        for path in [device.root.clone(), device.root.join("missing")] {
            assert!(matches!(
                refusal(&device, &path).await,
                Refusal::NotAVault(_)
            ));
        }
    }

    #[tokio::test]
    async fn a_vault_of_several_devices_is_refused() {
        let device = TestDevice::new();
        add_devices(&device.vault, 2).await;
        assert_eq!(
            refusal(&device, &device.vault).await,
            Refusal::EnrolledInSync
        );
    }

    #[tokio::test]
    async fn a_vault_that_another_process_holds_is_refused() {
        let device = TestDevice::new();
        // A second handle conflicts with the lock of this process as another process would.
        let other = File::create(device.vault.join(VAULT_LOCK_FILE)).expect("open the lock file");
        other.lock().expect("hold the vault");
        assert_eq!(
            refusal(&device, &device.vault).await,
            Refusal::OpenElsewhere
        );
        drop(other);
        admit(&device.folders.config, &device.vault)
            .await
            .expect("the freed vault opens");
        process_vault_lock().release();
    }

    #[tokio::test]
    async fn a_second_copy_of_the_app_is_refused() {
        let device = TestDevice::new();
        let first = lock_instance(&device.folders.config).expect("the first copy");
        assert_eq!(
            refusal(&device, &device.vault).await,
            Refusal::AlreadyRunning
        );
        drop(first);
    }
}
