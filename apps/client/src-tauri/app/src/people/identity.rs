//! The local person identity row and the device-local copy of the signing key.

use super::card_nonce::heal_unreadable_nonce;
use super::{ContactsError, IdentityView};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ganbaru_contacts::{
    CARD_NONCE_BYTES, PersonKeyPair, PersonPublicKey, decode_nonce, encode_nonce, random_bytes,
};
#[cfg(any(mobile, test))]
use ganbaru_sync_network::key_wrap::{self, KeyWrapper};
use ganbaru_sync_network::pairing::PairingManager;
use sqlx::{FromRow, SqlitePool};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Runtime};

#[cfg(desktop)]
const KEYRING_SERVICE: &str = "com.ganbaru.contacts";
const KEY_REFERENCE_PREFIX: &str = "person-key:";

/// The vault id and identity public key whose key copy this device has already confirmed, so
/// reconnect polls skip the lookup while the identity row still names that key.
static KEY_CONFIRMED: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Serializes identity creation and card nonce repair between Contacts commands and the sync
/// service.
static IDENTITY_CREATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Connects to the vault database after the person identity exists, for the commands whose rows
/// name their author by person id, such as Notes. The first such use of a vault creates the
/// identity; later uses read only the stored public key row. A linked device that cannot create it
/// waits for sync to deliver the coordinator's identity, and writes then refuse with a clear message
/// until it arrives.
pub(crate) async fn connect_with_identity<R: Runtime>(
    app: AppHandle<R>,
    db_url: String,
) -> Result<SqlitePool, String> {
    let pool = crate::db::connect_sqlite(app.clone(), db_url).await?;
    let has_identity =
        sqlx::query_scalar::<_, i64>("SELECT 1 FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(&pool)
            .await
            .map_err(|error| format!("read person identity: {error}"))?
            .is_some();
    if has_identity {
        return Ok(pool);
    }
    match ensure_identity(&app, &pool).await {
        Ok(_) | Err(ContactsError::IdentityUnavailable(_)) => Ok(pool),
        Err(error) => Err(format!("create person identity: {}", error.into_message())),
    }
}

/// The person identity as this device knows it.
pub(crate) struct LocalIdentity {
    pub public_key: PersonPublicKey,
    /// `None` while the stored nonce does not decode: a snapshot copy skips sync admission, so
    /// the row can hold one, and the rest of the identity stays usable until it is rotated.
    pub card_nonce: Option<[u8; CARD_NONCE_BYTES]>,
    pub card_revision: i64,
    /// Present only when this device holds a copy of the private key.
    pub key: Option<PersonKeyPair>,
}

impl LocalIdentity {
    pub(crate) fn view(&self) -> IdentityView {
        IdentityView {
            public_key: self.public_key.to_text(),
            contact_id: self.public_key.contact_id(),
            card_revision: self.card_revision,
            private_key_available: self.key.is_some(),
        }
    }

    pub(crate) fn signing_key(&self) -> Result<&PersonKeyPair, ContactsError> {
        self.key.as_ref().ok_or_else(|| {
            ContactsError::KeyUnavailable(
                "this device holds no copy of the person key yet".to_string(),
            )
        })
    }

    /// The nonce a card can carry, refused until an unreadable stored nonce is rotated.
    pub(crate) fn readable_nonce(&self) -> Result<[u8; CARD_NONCE_BYTES], ContactsError> {
        self.card_nonce
            .ok_or_else(|| ContactsError::Failed("the stored card nonce is unreadable".to_string()))
    }
}

#[derive(Debug, FromRow)]
pub(crate) struct IdentityRow {
    pub public_key: String,
    pub card_nonce: String,
    pub card_revision: i64,
}

/// The person identity with the current card state. An identity whose card row is missing reads
/// as no identity; creation always writes both rows together.
pub(crate) async fn load_identity_row(pool: &SqlitePool) -> Result<Option<IdentityRow>, String> {
    sqlx::query_as(
        "SELECT i.public_key, c.card_nonce, c.card_revision
         FROM contacts_local_identity i
         JOIN contact_card c ON c.key = 'card'
         WHERE i.singleton = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read person identity: {error}"))
}

/// Combines the identity row with a key copy, which is kept only when it matches the row. Only
/// the public key can fail: the card row replicates, so its nonce never decides whether the
/// person identity loads.
pub(crate) fn identity_from_row(
    row: IdentityRow,
    key_pkcs8: Option<&[u8]>,
) -> Result<LocalIdentity, String> {
    let public_key = PersonPublicKey::from_text(&row.public_key)
        .map_err(|_| "stored person public key is invalid".to_string())?;
    let card_nonce = decode_nonce(&row.card_nonce);
    let key = key_pkcs8
        .and_then(|bytes| PersonKeyPair::from_pkcs8(bytes).ok())
        .filter(|key| key.public_key() == public_key);
    Ok(LocalIdentity {
        public_key,
        card_nonce,
        card_revision: row.card_revision,
        key,
    })
}

/// The device-local copy of the person key when it matches `public_key`. It reads no vault
/// database, so it is usable while the vault is quiesced.
pub(crate) async fn person_key_matching<R: Runtime>(
    app: &AppHandle<R>,
    public_key: &PersonPublicKey,
) -> Result<Option<PersonKeyPair>, String> {
    let key = load_key(app).await?;
    Ok(key
        .and_then(|bytes| PersonKeyPair::from_pkcs8(&bytes).ok())
        .filter(|key| key.public_key() == *public_key))
}

/// Loads the identity with whichever key copy this device holds, without creating one.
pub(crate) async fn load_identity<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<Option<LocalIdentity>, String> {
    let identity = read_identity(pool, &|| load_key(app)).await?;
    Ok(identity.map(|(identity, _)| identity))
}

/// Reads the identity row, then the key copy `load_key` returns, and pairs the identity with the
/// card nonce text exactly as stored.
async fn read_identity<L, K>(
    pool: &SqlitePool,
    load_key: &L,
) -> Result<Option<(LocalIdentity, String)>, String>
where
    L: Fn() -> K,
    K: Future<Output = Result<Option<Vec<u8>>, String>>,
{
    let Some(row) = load_identity_row(pool).await? else {
        return Ok(None);
    };
    let stored_nonce = row.card_nonce.clone();
    let key = load_key().await?;
    identity_from_row(row, key.as_deref()).map(|identity| Some((identity, stored_nonce)))
}

/// The identity as found before any creation step.
pub(crate) enum ExistingIdentity {
    /// An identity whose card nonce is readable, after a repair when the stored one was not.
    Ready(Box<LocalIdentity>),
    /// No identity exists. The guard keeps creation to one caller until it is dropped.
    Missing(tokio::sync::MutexGuard<'static, ()>),
}

/// Loads the identity and heals an unreadable card nonce. A readable identity returns without
/// waiting on the creation lock. Otherwise the lock is taken and the row is read again, so a racing
/// caller never repairs or creates over what another caller just wrote.
pub(crate) async fn existing_identity<L, K>(
    pool: &SqlitePool,
    load_key: L,
) -> Result<ExistingIdentity, ContactsError>
where
    L: Fn() -> K,
    K: Future<Output = Result<Option<Vec<u8>>, String>>,
{
    if let Some((identity, _)) = read_identity(pool, &load_key).await?
        && identity.card_nonce.is_some()
    {
        return Ok(ExistingIdentity::Ready(Box::new(identity)));
    }
    let creating = IDENTITY_CREATION.lock().await;
    if let Some((identity, stored_nonce)) = read_identity(pool, &load_key).await? {
        return heal_unreadable_nonce(pool, identity, &stored_nonce)
            .await
            .map(|identity| ExistingIdentity::Ready(Box::new(identity)));
    }
    Ok(ExistingIdentity::Missing(creating))
}

/// Writes the identity and its first card in one transaction.
async fn insert_identity(
    pool: &SqlitePool,
    public_key: &str,
    card_nonce: &str,
    now: &str,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at) VALUES (1, ?, ?)",
    )
    .bind(public_key)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO contact_card (key, card_nonce, card_revision, updated_at)
         VALUES ('card', ?, 1, ?)",
    )
    .bind(card_nonce)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// Loads the identity, creating it on the first writable use of a vault that has none and
/// rotating a card nonce that does not decode.
pub(crate) async fn ensure_identity<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<LocalIdentity, ContactsError> {
    // Every key step names the vault read here, so a vault switch while this runs never moves
    // the key into another vault's entry.
    let vault_id = crate::vault::active_vault_id(app)?;
    // Callers race on a fresh vault, and a losing insert removes the stored key, so creation
    // runs under the guard `existing_identity` returns.
    let _creating = match existing_identity(pool, || load_key_for_vault(app, &vault_id)).await? {
        ExistingIdentity::Ready(identity) => return Ok(*identity),
        ExistingIdentity::Missing(creating) => creating,
    };
    if app.state::<PairingManager>().coordinator_pin()?.is_some() {
        return Err(ContactsError::IdentityUnavailable(
            "the coordinator creates the person identity".to_string(),
        ));
    }
    let (pkcs8, key) = PersonKeyPair::generate()
        .map_err(|error| ContactsError::Failed(format!("generate person key: {error}")))?;
    let mut card_nonce = [0u8; CARD_NONCE_BYTES];
    random_bytes(&mut card_nonce)
        .map_err(|error| ContactsError::Failed(format!("generate card nonce: {error}")))?;
    let public_key = key.public_key();
    store_key(app, &vault_id, pkcs8).await?;
    let now = super::store::format_time(super::store::now());
    let inserted = insert_identity(
        pool,
        &public_key.to_text(),
        &encode_nonce(&card_nonce),
        &now,
    )
    .await;
    if let Err(error) = inserted {
        let _ = remove_key(app, &vault_id).await;
        return Err(ContactsError::Failed(format!(
            "store person identity: {error}"
        )));
    }
    Ok(LocalIdentity {
        public_key,
        card_nonce: Some(card_nonce),
        card_revision: 1,
        key: Some(key),
    })
}

fn key_reference(vault_id: &str) -> String {
    format!("{KEY_REFERENCE_PREFIX}{vault_id}")
}

#[cfg(desktop)]
fn keyring_entry(vault_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, &key_reference(vault_id))
        .map_err(|error| format!("open person key store: {error}"))
}

#[cfg(desktop)]
fn read_key_sync(vault_id: &str) -> Result<Option<Vec<u8>>, String> {
    match keyring_entry(vault_id)?.get_password() {
        Ok(encoded) => URL_SAFE_NO_PAD
            .decode(encoded)
            .map(Some)
            .map_err(|error| format!("decode stored person key: {error}")),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!("read person key: {error}")),
    }
}

#[cfg(desktop)]
fn write_key_sync(vault_id: &str, pkcs8: &[u8]) -> Result<(), String> {
    keyring_entry(vault_id)?
        .set_password(&URL_SAFE_NO_PAD.encode(pkcs8))
        .map_err(|error| format!("store person key: {error}"))
}

#[cfg(desktop)]
fn remove_key_sync(vault_id: &str) -> Result<(), String> {
    match keyring_entry(vault_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("remove person key: {error}")),
    }
}

#[cfg(mobile)]
fn key_path<R: Runtime>(app: &AppHandle<R>, vault_id: &str) -> Result<std::path::PathBuf, String> {
    let directory = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("find app config directory: {error}"))?;
    Ok(person_key_path_in(&directory, vault_id))
}

/// The file that holds the device-local person key copy of `vault_id` on Android, inside the
/// app config directory `config_dir`.
#[cfg(any(mobile, test))]
pub(crate) fn person_key_path_in(
    config_dir: &std::path::Path,
    vault_id: &str,
) -> std::path::PathBuf {
    config_dir
        .join(crate::vault::key_protection::PERSON_KEY_DIRECTORY)
        .join(format!("{}.key", key_reference(vault_id).replace(':', "-")))
}

/// The person key of `vault_id` sealed in the file at `path` when it matches `public_key`. It
/// reads no vault database, so it is usable while the vault is quiesced.
#[cfg(any(mobile, test))]
pub(crate) fn person_key_file_matching(
    wrapper: &dyn KeyWrapper,
    path: &std::path::Path,
    vault_id: &str,
    public_key: &PersonPublicKey,
) -> Result<Option<PersonKeyPair>, String> {
    Ok(read_key_file(wrapper, path, vault_id)?
        .and_then(|bytes| PersonKeyPair::from_pkcs8(&bytes).ok())
        .filter(|key| key.public_key() == *public_key))
}

/// The person key of `vault_id` sealed in the file at `path`, sealed with the vault's platform
/// key.
#[cfg(any(mobile, test))]
fn read_key_file(
    wrapper: &dyn KeyWrapper,
    path: &std::path::Path,
    vault_id: &str,
) -> Result<Option<Vec<u8>>, String> {
    key_wrap::read_protected_file(
        wrapper,
        &key_wrap::vault_keys_alias(vault_id),
        &key_reference(vault_id),
        path,
    )
    .map_err(|error| format!("read person key: {error}"))
}

/// Seals the person key `pkcs8` of `vault_id` into the file at `path`.
#[cfg(any(mobile, test))]
pub(crate) fn write_key_file(
    wrapper: &dyn KeyWrapper,
    path: &std::path::Path,
    vault_id: &str,
    pkcs8: &[u8],
) -> Result<(), String> {
    key_wrap::write_protected_file(
        wrapper,
        &key_wrap::vault_keys_alias(vault_id),
        &key_reference(vault_id),
        path,
        pkcs8,
    )
    .map_err(|error| format!("store person key: {error}"))
}

#[cfg(mobile)]
fn remove_key_sync(path: &std::path::Path) -> Result<(), String> {
    key_wrap::remove_key_file(path).map_err(|error| format!("remove person key: {error}"))
}

/// The platform key that seals the person key on mobile.
#[cfg(mobile)]
fn platform_wrapper() -> std::sync::Arc<dyn KeyWrapper> {
    crate::vault::process_managers::process_managers().key_wrapper()
}

async fn load_key<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Vec<u8>>, String> {
    load_key_for_vault(app, &crate::vault::active_vault_id(app)?).await
}

pub(crate) async fn load_key_for_vault<R: Runtime>(
    #[cfg_attr(desktop, allow(unused_variables))] app: &AppHandle<R>,
    vault_id: &str,
) -> Result<Option<Vec<u8>>, String> {
    let vault_id = vault_id.to_string();
    #[cfg(desktop)]
    let task = tauri::async_runtime::spawn_blocking(move || read_key_sync(&vault_id));
    #[cfg(mobile)]
    let task = {
        let path = key_path(app, &vault_id)?;
        let wrapper = platform_wrapper();
        tauri::async_runtime::spawn_blocking(move || {
            read_key_file(wrapper.as_ref(), &path, &vault_id)
        })
    };
    task.await
        .map_err(|error| format!("person key task: {error}"))?
}

pub(crate) async fn store_key<R: Runtime>(
    #[cfg_attr(desktop, allow(unused_variables))] app: &AppHandle<R>,
    vault_id: &str,
    pkcs8: Vec<u8>,
) -> Result<(), String> {
    let vault_id = vault_id.to_string();
    #[cfg(desktop)]
    let task = tauri::async_runtime::spawn_blocking(move || write_key_sync(&vault_id, &pkcs8));
    #[cfg(mobile)]
    let task = {
        let path = key_path(app, &vault_id)?;
        let wrapper = platform_wrapper();
        tauri::async_runtime::spawn_blocking(move || {
            write_key_file(wrapper.as_ref(), &path, &vault_id, &pkcs8)
        })
    };
    task.await
        .map_err(|error| format!("person key task: {error}"))?
}

async fn remove_key<R: Runtime>(
    #[cfg_attr(desktop, allow(unused_variables))] app: &AppHandle<R>,
    vault_id: &str,
) -> Result<(), String> {
    forget_confirmation(vault_id);
    let vault_id = vault_id.to_string();
    #[cfg(desktop)]
    let task = tauri::async_runtime::spawn_blocking(move || remove_key_sync(&vault_id));
    #[cfg(mobile)]
    let task = {
        let path = key_path(app, &vault_id)?;
        tauri::async_runtime::spawn_blocking(move || remove_key_sync(&path))
    };
    task.await
        .map_err(|error| format!("person key task: {error}"))?
}

/// Whether the key `pkcs8` decodes and belongs to the identity `row` names.
pub(crate) fn key_matches_row(row: &IdentityRow, pkcs8: &[u8]) -> bool {
    let Ok(public_key) = PersonPublicKey::from_text(&row.public_key) else {
        return false;
    };
    PersonKeyPair::from_pkcs8(pkcs8).is_ok_and(|key| key.public_key() == public_key)
}

pub(crate) fn is_confirmed(vault_id: &str, public_key: &str) -> bool {
    KEY_CONFIRMED.lock().ok().is_some_and(|confirmed| {
        confirmed
            .as_ref()
            .is_some_and(|(vault, key)| vault == vault_id && key == public_key)
    })
}

pub(crate) fn confirm_key(vault_id: &str, public_key: &str) {
    if let Ok(mut confirmed) = KEY_CONFIRMED.lock() {
        *confirmed = Some((vault_id.to_string(), public_key.to_string()));
    }
}

/// Drops the confirmation of `vault_id`, whose key copy is being removed.
fn forget_confirmation(vault_id: &str) {
    if let Ok(mut confirmed) = KEY_CONFIRMED.lock()
        && confirmed
            .as_ref()
            .is_some_and(|(vault, _)| vault == vault_id)
    {
        *confirmed = None;
    }
}
