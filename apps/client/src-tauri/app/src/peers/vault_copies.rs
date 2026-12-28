//! What receiving a vault copy asks of the host that owns the vault folders. Staging, activation,
//! and the recovery of an interrupted swap share their journal with backup and restore, so the
//! host does them and this module names the seam.

use super::host::HostAnswer;
use std::path::{Path, PathBuf};

/// What happens to a folder that holds another vault when a received vault replaces it. A copy
/// of the same vault is always replaced with carry-forward and a rollback copy.
#[derive(Clone, Debug)]
pub(crate) enum ReplacedVault {
    /// Keep a folder that holds another vault whole beside the vault. Used on computers, where a
    /// first enrollment moves into its own folder instead.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    KeepOther,
    /// Write a portable backup of another vault into this folder first, refusing the replacement
    /// when the backup fails, then discard the replaced folder. A folder that is still the
    /// untouched Android starter when the swap begins is discarded without a backup. The starter
    /// is re-read inside snapshot quiescence, so a starter the user entered while the copy
    /// downloaded is backed up.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    BackUpUnlessStarter(PathBuf),
}

/// How recovery left a swap.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Recovery {
    /// No swap of the target is unfinished.
    Settled,
    /// A swap of the target is left as found, for the reason given.
    Pending(String),
}

/// What an interrupted snapshot activation left on disk, read after the swap journal of its
/// target is recovered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActivationDisk {
    /// How recovery left the swap of the target folder.
    pub(crate) swap: Recovery,
    /// Whether the staged copy is still there, so it never took the target's place.
    pub(crate) staging: bool,
    /// Whether the target folder holds the received vault.
    pub(crate) target_holds_vault: bool,
    /// Whether the target folder is the vault in use.
    pub(crate) target_active: bool,
}

/// A received copy that is staged and verified.
pub(crate) struct StagedCopy<'a> {
    pub(crate) staging: &'a Path,
    pub(crate) transfer_id: &'a str,
    pub(crate) vault_id: &'a str,
}

/// Stages received vault copies and makes them the vault in use. Every activation quiesces the
/// vault first and resumes it afterwards.
pub(crate) trait VaultCopies: Send + Sync {
    /// What happens to another vault that a copy replaces.
    fn replaced_vault_policy(&self) -> Result<ReplacedVault, String>;

    /// Staging folder of the transfer `transfer_id` beside the folder it replaces, so activation
    /// is a rename on one file system.
    fn staging_path(&self, transfer_id: &str) -> Result<PathBuf, String>;

    /// The folder a received copy replaces when it does not go into a new folder.
    fn replace_target(&self) -> Result<PathBuf, String>;

    /// Extracts the archive of `vault_id` into `staging` and validates it.
    fn stage_archive<'a>(
        &'a self,
        archive: &'a Path,
        staging: &'a Path,
        vault_id: &'a str,
    ) -> HostAnswer<'a, Result<(), String>>;

    /// Puts `copy` in the place of [`Self::replace_target`] and makes it the vault in use.
    fn activate<'a>(
        &'a self,
        copy: StagedCopy<'a>,
        previous: ReplacedVault,
    ) -> HostAnswer<'a, Result<(), String>>;

    /// Recovers the swap of `target` and reports what the activation of the copy staged at
    /// `staging` left there. Recovery only ever moves folders its swap journal names.
    fn observe_activation(
        &self,
        target: &Path,
        staging: &Path,
        vault_id: &str,
    ) -> Result<ActivationDisk, String>;

    /// The default vault folder of this platform.
    #[cfg(desktop)]
    fn default_vault_path(&self) -> Result<PathBuf, String>;

    /// Staging folder of the transfer `transfer_id` inside `parent`, the folder that will hold
    /// the vault.
    #[cfg(desktop)]
    fn staging_path_in(&self, parent: &Path, transfer_id: &str) -> PathBuf;

    /// Chooses the folder a first enrollment on a computer activates the synced vault in: the
    /// `chosen` folder when it is free, else a free folder at or beside `default` named after
    /// the vault.
    #[cfg(desktop)]
    fn resolve_join_folder(
        &self,
        chosen: Option<&Path>,
        default: &Path,
        vault_display_name: &str,
    ) -> Result<PathBuf, String>;

    /// Moves `copy` into `target`, a missing or empty folder, and makes it the vault in use.
    #[cfg(desktop)]
    fn activate_in_new_folder<'a>(
        &'a self,
        copy: StagedCopy<'a>,
        target: PathBuf,
    ) -> HostAnswer<'a, Result<(), String>>;

    /// Makes the received vault `vault_id` in `target`, which an interrupted activation moved
    /// into place, the vault in use.
    #[cfg(desktop)]
    fn select_activated<'a>(
        &'a self,
        target: &'a Path,
        vault_id: &'a str,
    ) -> HostAnswer<'a, Result<(), String>>;
}
