//! The active vault as the last full check resolved it, so a command reaches the open pool
//! without reading the filesystem again.
//!
//! Only the way to an already open pool is remembered. A caller that receives a folder or an id
//! still runs the full checks of [`crate::active_vault_in`]. An entry answers while all of these
//! hold, and anything else is a miss that runs every check again:
//!
//! - The generation is the one the check ran in. Every path that changes the active vault bumps
//!   it: a transition that takes the exclusive connection gate (selection, restore, replacement,
//!   snapshot), a write of another active path, and a full check that rejects the vault or finds
//!   another one.
//! - This process still holds the vault lock of that folder.
//! - The registry still has a writable pool open on that database.
//! - A full check passed within [`RECHECK_AFTER`], which bounds how long a change made outside
//!   the app goes unseen. The open pool keeps its own file handles through such a change.

use super::{DatabaseState, open_vault_read_write};
use crate::vault_lock::VaultLockRegistry;
use ganbaru_sync_replica::backup::VaultManifest;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Longest time an entry answers without a full check. The desktop activity observer runs one
/// every few seconds, so commands rarely run their own.
const RECHECK_AFTER: Duration = Duration::from_secs(10);

/// One resolved vault and the check that admitted it.
#[derive(Debug)]
struct Entry {
    config_dir: PathBuf,
    root: PathBuf,
    vault_id: String,
    checked_at: Instant,
}

#[derive(Debug)]
struct Slot {
    generation: u64,
    /// The vault resolved in the current generation.
    entry: Option<Entry>,
}

/// The resolved active vault of a process and the generation of that choice.
#[derive(Debug)]
pub struct ResolvedVault {
    slot: Mutex<Slot>,
}

static RESOLVED_VAULT: ResolvedVault = ResolvedVault::new();

/// The resolved vault of this process, shared by the app and a headless sync pass.
pub fn resolved_vault() -> &'static ResolvedVault {
    &RESOLVED_VAULT
}

/// An open pool with the identity of the vault it belongs to.
pub struct ActiveVault {
    pub pool: SqlitePool,
    pub vault_id: String,
    generation: u64,
}

impl ActiveVault {
    /// Whether no change of the active vault was recorded since this pool was resolved.
    pub fn is_current(&self) -> bool {
        resolved_vault().generation() == self.generation
    }
}

impl Default for ResolvedVault {
    fn default() -> Self {
        Self::new()
    }
}

impl ResolvedVault {
    pub const fn new() -> Self {
        Self {
            slot: Mutex::new(Slot {
                generation: 0,
                entry: None,
            }),
        }
    }

    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn generation(&self) -> u64 {
        self.slot().generation
    }

    /// Forgets the resolved vault, so the next connection runs every check.
    pub fn invalidate(&self) {
        let mut slot = self.slot();
        slot.generation += 1;
        slot.entry = None;
    }

    /// Takes the outcome of a full check of `config_dir` that started at `started`. The same
    /// vault extends the entry; a rejection, no vault, or another vault invalidates it.
    pub fn observe(
        &self,
        config_dir: &Path,
        started: Instant,
        found: Option<(&Path, &VaultManifest)>,
    ) {
        let mut slot = self.slot();
        let Some(entry) = slot
            .entry
            .as_mut()
            .filter(|entry| entry.config_dir == config_dir)
        else {
            return;
        };
        if found.is_some_and(|(root, manifest)| {
            entry.root == root && entry.vault_id == manifest.vault_id
        }) {
            entry.checked_at = entry.checked_at.max(started);
        } else {
            slot.generation += 1;
            slot.entry = None;
        }
    }

    /// The root, id, and generation of the entry that answers for `config_dir` at `now`.
    fn current(&self, config_dir: &Path, now: Instant) -> Option<(PathBuf, String, u64)> {
        let slot = self.slot();
        let entry = slot.entry.as_ref()?;
        (entry.config_dir == config_dir
            && now.saturating_duration_since(entry.checked_at) < RECHECK_AFTER)
            .then(|| (entry.root.clone(), entry.vault_id.clone(), slot.generation))
    }

    /// Remembers a checked vault unless the active vault changed since `generation`.
    fn record(&self, generation: u64, entry: Entry) {
        let mut slot = self.slot();
        if slot.generation == generation {
            slot.entry = Some(entry);
        }
    }

    /// Opens the active vault of `config_dir` read-write through `registry`, fenced by `lock`.
    /// The caller holds the connection gate for reading.
    pub(super) async fn open(
        &self,
        lock: &VaultLockRegistry,
        registry: &DatabaseState,
        config_dir: &Path,
    ) -> Result<ActiveVault, String> {
        if let Some((root, vault_id, generation)) = self.current(config_dir, Instant::now())
            && lock.holds(&root)
            && let Some(pool) = registry.open_pool(crate::database_path(&root)).await
        {
            return Ok(ActiveVault {
                pool,
                vault_id,
                generation,
            });
        }
        let started = Instant::now();
        let generation = self.generation();
        let (root, manifest) = crate::active_vault_checked_by(self, config_dir)?;
        lock.acquire(&root)?;
        let pool = open_vault_read_write(registry, crate::database_path(&root)).await?;
        let vault_id = manifest.vault_id;
        self.record(
            generation,
            Entry {
                config_dir: config_dir.to_path_buf(),
                root,
                vault_id: vault_id.clone(),
                checked_at: started,
            },
        );
        Ok(ActiveVault {
            pool,
            vault_id,
            generation,
        })
    }
}

#[cfg(test)]
mod tests;
