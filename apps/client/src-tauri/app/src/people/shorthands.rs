//! Shorthands that resolve the local person of an app handle.

use ganbaru_people::ContactsError;
use ganbaru_people::identity::{LocalIdentity, LocalPerson};
use ganbaru_people::keys::{self, PersonKeyStore};
use ganbaru_people::profile::{self, CardProfile};
use ganbaru_sync_network::pairing::PairingManager;
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// The local person of this app's active vault.
pub(crate) fn local_person<R: Runtime>(app: &AppHandle<R>) -> Result<LocalPerson, String> {
    let vault = crate::vault::access(app)?;
    let pairing = app
        .try_state::<PairingManager>()
        .ok_or("the vault is still starting; retry in a moment")?
        .inner()
        .clone();
    #[cfg(desktop)]
    let keys: Arc<dyn PersonKeyStore> = Arc::new(keys::KeyringPersonKeys);
    #[cfg(mobile)]
    let keys: Arc<dyn PersonKeyStore> = Arc::new(keys::SealedPersonKeys::new(
        vault.config_dir().to_path_buf(),
        crate::vault::process_managers::process_managers().key_wrapper(),
    ));
    Ok(LocalPerson::new(vault, pairing, keys))
}

/// Opens the database `db_url` names after the person identity exists, see
/// [`LocalPerson::connect`].
pub(crate) async fn connect_with_identity<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<SqlitePool, String> {
    local_person(&app)?.connect(&db_url).await
}

/// Loads the identity, see [`LocalPerson::load_identity`].
pub(crate) async fn load_identity<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<Option<LocalIdentity>, String> {
    local_person(app)?.load_identity(pool).await
}

/// Loads or creates the identity, see [`LocalPerson::ensure_identity`].
pub(crate) async fn ensure_identity<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<LocalIdentity, ContactsError> {
    local_person(app)?.ensure_identity(pool).await
}

/// Reads the card profile of this app's active vault.
pub(crate) async fn read_profile<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<CardProfile, ContactsError> {
    profile::read_profile(&crate::vault::preference_service(app)?).await
}
