//! Shell abilities this app does not have.

use ganbaru_peers::host::{PeersEvent, PeersEvents, PeersPlatform};
use ganbaru_vault_backup::context::{BackupDocuments, DocumentAnswer};
use std::path::{Path, PathBuf};

/// A shell without sync views, a second vault, or backup pickers. The app never enrolls in sync
/// and never replaces its vault.
pub struct QuietShell;

impl PeersEvents for QuietShell {
    fn emit(&self, _event: PeersEvent<'_>) {}
}

impl PeersPlatform for QuietShell {
    fn reload_views(&self) -> Result<(), String> {
        Err("this app keeps the vault it was started with".to_owned())
    }
}

impl BackupDocuments for QuietShell {
    fn pick_backup<'a>(&'a self, _transfer: &'a Path) -> DocumentAnswer<'a, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_save_path(&self, _file_name: String) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_new_vault_folder(&self) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }

    fn pick_automatic_backup_folder(
        &self,
        _start_directory: Option<PathBuf>,
    ) -> DocumentAnswer<'_, Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }
}
