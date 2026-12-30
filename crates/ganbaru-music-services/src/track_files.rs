//! Keeps the synced copies of local files in step with the playlists that ask for them.
//!
//! One idempotent pass compares the library with the files of this device. It names the file of
//! each wanted track so that other devices fetch it, clears the name when no playlist asks for
//! the track, and records which copies arrived here. A desktop shares the user's own file in
//! place. Android reads files only through documents, so there the pass copies the file into the
//! vault first.

use crate::session::MusicService;
use ganbaru_music_library::track_files::{
    self, SyncedTrack, TrackCopy, content_type_of, copy_path,
};
use ganbaru_sync::domains::music::MAX_TRACK_BYTES;
use ganbaru_sync::manifest::vault::music;
#[cfg(desktop)]
use ganbaru_sync_replica::assets::FileStamp;
use ganbaru_sync_replica::assets::{AssetOriginal, AssetOriginals};
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::db::resolved_vault::ActiveVault;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Quiet time after the last change before the pass runs, so a burst of changes runs it once.
const DEBOUNCE: Duration = Duration::from_secs(2);

/// Tracks between two saves, so a stopped first pass over a large library keeps its progress.
const BATCH: usize = 32;

/// Name of the file that a document is copied to before its digest is known.
#[cfg(target_os = "android")]
const INCOMING_FILE: &str = "incoming-music-track";

/// Copies the media at a locator to a file in the private storage of the app, reading at most
/// the given number of bytes.
#[cfg(target_os = "android")]
pub type TrackCopier = Box<
    dyn Fn(
            String,
            PathBuf,
            u64,
        ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send>>
        + Send
        + Sync,
>;

/// Tables whose rows decide which files sync and where they are.
const TABLES: [&str; 4] = [
    music::ITEMS.name,
    music::LOCATIONS.name,
    music::PLAYLISTS.name,
    music::MEMBERSHIPS.name,
];

/// What asked for a pass, which decides whether unwanted tracks are cleared.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackChange {
    /// The user changed the library on this device or opened the app, so its rows are complete.
    Settled,
    /// Rows or files arrived. Rows of one change can arrive in parts, so only the device that
    /// shares the file in place clears an unwanted track.
    Arriving,
}

/// The pass that waits for its quiet time, and the one that runs.
#[derive(Default)]
pub(crate) struct TrackFileScheduler {
    pending: Mutex<Pending>,
    running: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Pending {
    generation: u64,
    settled: bool,
}

impl TrackFileScheduler {
    fn add(&self, change: TrackChange) -> Option<u64> {
        let mut pending = self.pending.lock().ok()?;
        pending.settled |= change == TrackChange::Settled;
        pending.generation = pending.generation.wrapping_add(1);
        Some(pending.generation)
    }

    /// The change to run for when no later one restarted the timer.
    fn take_if_current(&self, generation: u64) -> Option<TrackChange> {
        let mut pending = self.pending.lock().ok()?;
        (pending.generation == generation).then(|| {
            if std::mem::take(&mut pending.settled) {
                TrackChange::Settled
            } else {
                TrackChange::Arriving
            }
        })
    }
}

/// Schedules a pass when `tables` hold what decides about synced files.
pub fn on_sync_changes(service: &MusicService, tables: &[String]) {
    if tables.iter().any(|table| TABLES.contains(&table.as_str())) {
        schedule(service, TrackChange::Arriving);
    }
}

/// Schedules one debounced pass.
pub fn schedule(service: &MusicService, change: TrackChange) {
    let Some(generation) = service.track_files().add(change) else {
        return;
    };
    let worker = service.clone();
    service.vault().runtime().spawn(async move {
        tokio::time::sleep(DEBOUNCE).await;
        let Some(change) = worker.track_files().take_if_current(generation) else {
            return;
        };
        if let Err(error) = reconcile(&worker, change).await {
            eprintln!("synced music files: {error}");
        }
    });
}

/// Whether the pass still writes to the active vault. The generation of the resolved vault also
/// moves when the same vault stays active, so a moved one stops the pass only when the vault is
/// another one or its pool closed.
fn still_active(vault: &VaultAccess, active: &ActiveVault) -> Result<bool, String> {
    Ok(active.is_current() || (!active.pool.is_closed() && vault.vault_id()? == active.vault_id))
}

/// Runs one pass and tells open views when an item changed.
pub async fn reconcile(service: &MusicService, change: TrackChange) -> Result<(), String> {
    let _running = service.track_files().running.lock().await;
    let vault = service.vault();
    let active = vault.connect_active().await?;
    let vault_root = vault.vault_path()?;
    let config_dir = vault.config_dir().to_path_buf();
    let bindings = vault
        .app_state()?
        .music_root_bindings
        .get(&active.vault_id)
        .cloned()
        .unwrap_or_default();
    let tracks = track_files::synced_tracks(&active.pool)
        .await
        .map_err(|error| error.to_string())?;
    let mut originals = AssetOriginals::load(&config_dir, &active.vault_id)?;
    let listed = originals.clone();
    let mut saved = listed.clone();
    let mut changed = false;
    for batch in tracks.chunks(BATCH) {
        if !still_active(vault, &active)? {
            return Ok(());
        }
        // Hashing takes long, so it comes first: a sync pass finds the list of originals saved
        // almost as soon as the names.
        let mut files = Vec::with_capacity(batch.len());
        for track in batch {
            let previous = listed.get(&track.item_id).cloned();
            let shared = shared_file(service, track, &bindings, previous.clone(), &vault_root)
                .await
                .unwrap_or_else(|error| {
                    eprintln!("synced music file of {}: {error}", track.item_id);
                    None
                });
            if !still_active(vault, &active)? {
                return Ok(());
            }
            files.push((track, previous, shared));
        }
        let mut received = BTreeMap::new();
        for (track, previous, shared) in files {
            let copy = match next_copy(track, previous.as_ref(), shared.as_ref(), change) {
                Some(next) => {
                    let expected = track.copy.as_ref().map(|copy| copy.sha256.as_str());
                    let set = track_files::set_copy(
                        &active.pool,
                        &track.item_id,
                        expected,
                        next.as_ref(),
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                    changed |= set;
                    if set { next } else { track.copy.clone() }
                }
                None => track.copy.clone(),
            };
            if let Some(SharedFile {
                original: Some(original),
                ..
            }) = shared
            {
                originals.insert(track.item_id.clone(), original);
            }
            let holds = copy
                .and_then(|copy| copy_path(&vault_root, &copy.sha256, &copy.content_type))
                .is_some_and(|path| path.is_file());
            if holds != track.received {
                received.insert(track.item_id.clone(), holds);
            }
        }
        changed |= !received.is_empty();
        track_files::record_received(&active.pool, &received)
            .await
            .map_err(|error| error.to_string())?;
        save(&originals, &mut saved, &config_dir, &active.vault_id)?;
    }
    let wanted: BTreeSet<&str> = tracks
        .iter()
        .filter(|track| track.wanted)
        .map(|track| track.item_id.as_str())
        .collect();
    originals.retain(|item| wanted.contains(item));
    save(&originals, &mut saved, &config_dir, &active.vault_id)?;
    if changed {
        service.neighbors().library_changed(music::ITEMS.name);
    }
    Ok(())
}

fn save(
    originals: &AssetOriginals,
    saved: &mut AssetOriginals,
    config_dir: &Path,
    vault_id: &str,
) -> Result<(), String> {
    if originals != saved {
        originals.save(config_dir, vault_id)?;
        *saved = originals.clone();
    }
    Ok(())
}

/// The file of a track that this device shares.
struct SharedFile {
    copy: TrackCopy,
    /// The user's own file, when it is shared in place.
    original: Option<AssetOriginal>,
}

/// What the item must name as its copy, or `None` to leave it as it is.
///
/// The first device with the file names it. A later version replaces the name only on the device
/// that shared the named version, so two devices with different files never take turns.
fn next_copy(
    track: &SyncedTrack,
    previous: Option<&AssetOriginal>,
    shared: Option<&SharedFile>,
    change: TrackChange,
) -> Option<Option<TrackCopy>> {
    let shared_the_named = track
        .copy
        .as_ref()
        .is_some_and(|copy| previous.is_some_and(|previous| previous.sha256 == copy.sha256));
    if !track.wanted {
        let clears = track.copy.is_some() && (change == TrackChange::Settled || shared_the_named);
        return clears.then_some(None);
    }
    let shared = shared?;
    match &track.copy {
        None => Some(Some(shared.copy.clone())),
        Some(named) if shared_the_named && named.sha256 != shared.copy.sha256 => {
            Some(Some(shared.copy.clone()))
        }
        Some(_) => None,
    }
}

/// The user's own file of a wanted track, hashed again only when it changed.
#[cfg(desktop)]
async fn shared_file(
    _service: &MusicService,
    track: &SyncedTrack,
    bindings: &BTreeMap<String, String>,
    known: Option<AssetOriginal>,
    _vault_root: &Path,
) -> Result<Option<SharedFile>, String> {
    if !track.wanted {
        return Ok(None);
    }
    let candidates: Vec<(PathBuf, &'static str)> = track
        .locations
        .iter()
        .filter_map(|location| {
            let path = ganbaru_music_library::session::queue::resolve_path(
                bindings.get(&location.root_id),
                Some(&location.relative_path),
            )?;
            Some((
                PathBuf::from(path),
                content_type_of(&location.relative_path)?,
            ))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(None);
    }
    tokio::task::spawn_blocking(move || {
        for (path, content_type) in candidates {
            if let Some(original) = hash_original(&path, known.as_ref())? {
                let byte_size = u32::try_from(original.stamp.byte_size)
                    .map_err(|_| "the file is larger than a synced track".to_string())?;
                return Ok(Some(SharedFile {
                    copy: TrackCopy {
                        sha256: original.sha256.clone(),
                        content_type: content_type.to_string(),
                        byte_size,
                    },
                    original: Some(original),
                }));
            }
        }
        Ok(None)
    })
    .await
    .map_err(|error| format!("hash the file: {error}"))?
}

/// The digest of the file at `path`, or `None` for a file that is absent, empty, too large to
/// sync, or changing right now.
#[cfg(desktop)]
fn hash_original(
    path: &Path,
    known: Option<&AssetOriginal>,
) -> Result<Option<AssetOriginal>, String> {
    let read = || FileStamp::read(path).map_err(|error| format!("inspect the file: {error}"));
    let Some(stamp) = read()? else {
        return Ok(None);
    };
    if stamp.byte_size == 0 || stamp.byte_size > u64::from(MAX_TRACK_BYTES) {
        return Ok(None);
    }
    if let Some(known) = known.filter(|known| known.path == path && known.stamp == stamp) {
        return Ok(Some(known.clone()));
    }
    let sha256 = digest(path)?;
    Ok((read()? == Some(stamp)).then(|| AssetOriginal {
        path: path.to_path_buf(),
        stamp,
        sha256,
    }))
}

fn digest(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| format!("open the file: {error}"))?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher).map_err(|error| format!("read the file: {error}"))?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// The copy in the vault of a wanted track that no device shares yet, made from the document of
/// this device.
#[cfg(target_os = "android")]
async fn shared_file(
    service: &MusicService,
    track: &SyncedTrack,
    bindings: &BTreeMap<String, String>,
    _known: Option<AssetOriginal>,
    vault_root: &Path,
) -> Result<Option<SharedFile>, String> {
    if !track.wanted || track.copy.is_some() {
        return Ok(None);
    }
    let source = track
        .locations
        .iter()
        .filter(|location| location.available)
        .find_map(|location| {
            let locator = ganbaru_music_library::session::queue::resolve_path(
                bindings.get(&location.root_id),
                Some(&location.relative_path),
            )?;
            Some((locator, content_type_of(&location.relative_path)?))
        });
    let Some((locator, content_type)) = source else {
        return Ok(None);
    };
    let vault = service.vault().clone();
    let incoming = vault.config_dir().join(INCOMING_FILE);
    if !ganbaru_sync_replica::assets::has_bulk_space(vault_root, MAX_TRACK_BYTES) {
        return Err("this device is low on storage".to_string());
    }
    service.copy_track(locator, incoming.clone()).await?;
    let vault_root = vault_root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let kept = keep_copy(&vault, &vault_root, &incoming, content_type);
        if kept.is_err() {
            let _ = std::fs::remove_file(&incoming);
        }
        kept
    })
    .await
    .map_err(|error| format!("keep the copy: {error}"))?
    .map(|copy| {
        Some(SharedFile {
            copy,
            original: None,
        })
    })
}

/// Moves a complete copy to its place in the vault.
#[cfg(target_os = "android")]
fn keep_copy(
    vault: &VaultAccess,
    vault_root: &Path,
    incoming: &Path,
    content_type: &str,
) -> Result<TrackCopy, String> {
    let sha256 = digest(incoming)?;
    let byte_size = std::fs::metadata(incoming)
        .map_err(|error| format!("inspect the copy: {error}"))?
        .len();
    let byte_size = u32::try_from(byte_size)
        .ok()
        .filter(|size| (1..=MAX_TRACK_BYTES).contains(size))
        .ok_or("the file is empty or larger than a synced track")?;
    let target =
        copy_path(vault_root, &sha256, content_type).ok_or("the copy has no place in the vault")?;
    let writable = vault.writable_vault_path()?;
    if *writable != *vault_root {
        return Err("the active vault changed".to_string());
    }
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("create the folder of synced tracks: {error}"))?;
    }
    std::fs::rename(incoming, &target).map_err(|error| format!("keep the copy: {error}"))?;
    Ok(TrackCopy {
        sha256,
        content_type: content_type.to_string(),
        byte_size,
    })
}

#[cfg(all(test, desktop))]
mod tests;
