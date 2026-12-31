//! The vault copies that sync receives, on the staging folders, the swap journal, and the switch
//! of the vault in use that restore has.

use crate::{VaultBackups, backup};
use ganbaru_peers::host::HostAnswer;
use ganbaru_peers::vault_copies::{ActivationDisk, ReplacedVault, StagedCopy, VaultCopies};
use std::path::{Path, PathBuf};

#[cfg(target_os = "ios")]
const UNAVAILABLE: &str = "LAN sync is not available on iOS";

/// Stages and activates received copies with the vault folders of this device.
#[cfg_attr(target_os = "ios", allow(dead_code))]
pub struct LocalVaultCopies(VaultBackups);

impl LocalVaultCopies {
    pub fn new(backups: VaultBackups) -> Self {
        Self(backups)
    }
}

impl VaultCopies for LocalVaultCopies {
    fn replaced_vault_policy(&self) -> Result<ReplacedVault, String> {
        #[cfg(target_os = "android")]
        return crate::replaced_vaults::replaced_vaults_root(&self.0)
            .map(ReplacedVault::BackUpUnlessStarter);
        #[cfg(not(target_os = "android"))]
        Ok(ReplacedVault::KeepOther)
    }

    fn staging_path(&self, transfer_id: &str) -> Result<PathBuf, String> {
        #[cfg(target_os = "android")]
        return backup::android_snapshot_staging_path(&self.0, transfer_id);
        #[cfg(desktop)]
        return backup::active_snapshot_staging_path(&self.0, transfer_id);
        #[cfg(target_os = "ios")]
        {
            let _ = transfer_id;
            Err(UNAVAILABLE.to_string())
        }
    }

    fn replace_target(&self) -> Result<PathBuf, String> {
        #[cfg(not(target_os = "ios"))]
        return backup::snapshot_replace_target(&self.0);
        #[cfg(target_os = "ios")]
        Err(UNAVAILABLE.to_string())
    }

    fn stage_archive<'a>(
        &'a self,
        archive: &'a Path,
        staging: &'a Path,
        vault_id: &'a str,
    ) -> HostAnswer<'a, Result<(), String>> {
        Box::pin(async move {
            backup::stage_snapshot_archive(archive, staging, vault_id)
                .await
                .map(drop)
        })
    }

    fn activate<'a>(
        &'a self,
        copy: StagedCopy<'a>,
        previous: ReplacedVault,
    ) -> HostAnswer<'a, Result<(), String>> {
        Box::pin(async move {
            #[cfg(desktop)]
            use backup::activate_active_snapshot as activate_snapshot;
            #[cfg(target_os = "android")]
            use backup::activate_android_snapshot as activate_snapshot;
            #[cfg(not(target_os = "ios"))]
            return activate_snapshot(
                &self.0,
                copy.staging,
                copy.transfer_id,
                copy.vault_id,
                previous,
            )
            .await
            .map(drop);
            #[cfg(target_os = "ios")]
            {
                let _ = (copy, previous);
                Err(UNAVAILABLE.to_string())
            }
        })
    }

    fn observe_activation(
        &self,
        target: &Path,
        staging: &Path,
        vault_id: &str,
    ) -> Result<ActivationDisk, String> {
        backup::observe_snapshot_activation(&self.0, target, staging, vault_id)
    }

    #[cfg(desktop)]
    fn default_vault_path(&self) -> Result<PathBuf, String> {
        self.0.default_vault_path()
    }

    #[cfg(desktop)]
    fn staging_path_in(&self, parent: &Path, transfer_id: &str) -> PathBuf {
        backup::snapshot_staging_path_in(parent, transfer_id)
    }

    #[cfg(desktop)]
    fn resolve_join_folder(
        &self,
        chosen: Option<&Path>,
        default: &Path,
        vault_display_name: &str,
    ) -> Result<PathBuf, String> {
        backup::resolve_join_folder(chosen, default, vault_display_name)
    }

    #[cfg(desktop)]
    fn activate_in_new_folder<'a>(
        &'a self,
        copy: StagedCopy<'a>,
        target: PathBuf,
    ) -> HostAnswer<'a, Result<(), String>> {
        Box::pin(async move {
            backup::activate_snapshot_in_new_folder(
                &self.0,
                copy.staging,
                target,
                copy.transfer_id,
                copy.vault_id,
            )
            .await
            .map(drop)
        })
    }

    #[cfg(desktop)]
    fn select_activated<'a>(
        &'a self,
        target: &'a Path,
        vault_id: &'a str,
    ) -> HostAnswer<'a, Result<(), String>> {
        Box::pin(backup::select_activated_snapshot(&self.0, target, vault_id))
    }
}
