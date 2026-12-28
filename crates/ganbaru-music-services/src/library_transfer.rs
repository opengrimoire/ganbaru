//! Playlist transfer between vaults: preview, commit, and export, one at a time.

use ganbaru_music_library::{
    MusicInterchangeImportResult, MusicLibraryError, MusicLibraryResult, MusicTransferCommit,
    MusicTransferExport, MusicTransferFormat, MusicTransferPreview, MusicTransferSource, transfer,
};
use ganbaru_vault::access::VaultAccess;
use tokio::sync::{Semaphore, SemaphorePermit};

use crate::library_work::{connect, connection_error};
#[cfg(desktop)]
use crate::session::MusicService;

/// Parsing and serialization run on one bounded native worker, never on a WebView thread.
static MUSIC_TRANSFER_WORKERS: Semaphore = Semaphore::const_new(1);

/// The contents of an export and the file extension that names its format.
pub struct TransferFile {
    pub contents: String,
    pub extension: &'static str,
}

/// Reads a transfer source against the active vault without changing it.
pub async fn preview_transfer(
    vault: &VaultAccess,
    db_url: &str,
    vault_id: String,
    source: MusicTransferSource,
) -> MusicLibraryResult<MusicTransferPreview> {
    let permit = reserve_worker()?;
    ensure_active_vault(vault, &vault_id)?;
    let pool = connect(vault, db_url).await?;
    let worker = vault.clone();
    vault
        .runtime()
        .spawn_blocking(move || {
            let _permit = permit;
            ensure_active_vault(&worker, &vault_id)?;
            let bindings = transfer_bindings(&worker)?;
            worker
                .runtime()
                .block_on(transfer::preview(&pool, &source, &bindings))
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("prepare Music transfer", error))?
}

/// Writes a previewed transfer into the active vault.
///
/// A transfer may bring Calendar soundtrack assignments, which the sleeping Calendar check only
/// notices when `owner` is told.
pub async fn commit_transfer(
    vault: &VaultAccess,
    #[cfg(desktop)] owner: Option<&MusicService>,
    db_url: &str,
    vault_id: String,
    request: MusicTransferCommit,
) -> MusicLibraryResult<MusicInterchangeImportResult> {
    let permit = reserve_worker()?;
    ensure_active_vault(vault, &vault_id)?;
    let pool = connect(vault, db_url).await?;
    let worker = vault.clone();
    let result = vault
        .runtime()
        .spawn_blocking(move || {
            let _permit = permit;
            ensure_active_vault(&worker, &vault_id)?;
            let bindings = transfer_bindings(&worker)?;
            worker
                .runtime()
                .block_on(transfer::commit(&pool, request, &bindings))
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("commit Music transfer", error))??;
    #[cfg(desktop)]
    if let Some(Err(error)) = owner.map(MusicService::calendar_changed) {
        eprintln!("wake the Calendar soundtrack check after a Music transfer: {error}");
    }
    Ok(result)
}

/// Serializes the requested playlists for a file that the caller saves.
pub async fn export_transfer(
    vault: &VaultAccess,
    db_url: &str,
    vault_id: String,
    request: MusicTransferExport,
) -> MusicLibraryResult<TransferFile> {
    let permit = reserve_worker()?;
    ensure_active_vault(vault, &vault_id)?;
    let pool = connect(vault, db_url).await?;
    let extension = match request.format {
        MusicTransferFormat::Json => "json",
        MusicTransferFormat::M3u8 => "m3u8",
    };
    let worker = vault.clone();
    let contents = vault
        .runtime()
        .spawn_blocking(move || {
            let _permit = permit;
            ensure_active_vault(&worker, &vault_id)?;
            let bindings = transfer_bindings(&worker)?;
            worker
                .runtime()
                .block_on(transfer::export(&pool, &request, &bindings))
        })
        .await
        .map_err(|error| MusicLibraryError::runtime("prepare Music export", error))??;
    Ok(TransferFile {
        contents,
        extension,
    })
}

fn reserve_worker() -> MusicLibraryResult<SemaphorePermit<'static>> {
    MUSIC_TRANSFER_WORKERS
        .try_acquire()
        .map_err(|_| MusicLibraryError::conflict("Another Music transfer is being prepared"))
}

fn ensure_active_vault(vault: &VaultAccess, expected_id: &str) -> MusicLibraryResult<()> {
    if vault.vault_id().map_err(connection_error)? != expected_id {
        return Err(MusicLibraryError::conflict(
            "The active vault changed during Music transfer",
        ));
    }
    Ok(())
}

/// Loads the active vault's device-local root bindings from native state.
fn transfer_bindings(vault: &VaultAccess) -> MusicLibraryResult<Vec<transfer::TransferBinding>> {
    let vault_id = vault
        .vault_id()
        .map_err(|error| MusicLibraryError::runtime("resolve transfer vault", error))?;
    let state = vault
        .app_state()
        .map_err(|error| MusicLibraryError::runtime("read music root bindings", error))?;
    transfer::bindings(
        state
            .music_root_bindings
            .get(&vault_id)
            .into_iter()
            .flatten(),
    )
}
