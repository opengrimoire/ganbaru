//! The managed asset files of the active vault as the sync service and the hub move them.
//! Reads and staging use the vault root resolved when the store opens, and opening removes the
//! stale temporary files that transfers of a stopped process left. Each commit holds the
//! replicated asset permit of the domain that owns the asset class for that one file, so a vault
//! replacement fences it, and tells the frontend which tables reference the arrived asset so views
//! waiting for it load again.

use super::assets::{
    AssetStore, AssetStoreError, ContentAddressedStore, InFlightAssets, STALE_STAGING_AGE,
    StagedAsset,
};
use super::host::SyncHost;
use ganbaru_music_library::managed_artwork;
use ganbaru_notes::assets::{files, page_covers, page_icons};
use ganbaru_quick_notes::{images, recordings};
use ganbaru_sync::Engine;
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::manifest::vault::chat::ATTACHMENTS_CLASS;
use ganbaru_sync::manifest::vault::music::ARTWORK_CLASS;
use ganbaru_sync::manifest::vault::notes::{FILES_CLASS, PAGE_COVERS_CLASS, PAGE_ICONS_CLASS};
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_sync::manifest::vault::projects::ICON_CLASS;
use ganbaru_sync::manifest::vault::quick_notes::{IMAGES_CLASS, RECORDINGS_CLASS};
use std::path::PathBuf;

pub(super) struct ActiveVaultAssets<H: SyncHost> {
    host: H,
    root: PathBuf,
    files: ContentAddressedStore,
    engine: Engine,
}

impl<H: SyncHost> ActiveVaultAssets<H> {
    /// The asset files of the active vault, which must be `vault_id`, with the content checks
    /// of every class that has one.
    pub(super) fn open(host: &H, vault_id: &str) -> Result<Self, String> {
        if host.active_vault_id()? != vault_id {
            return Err("the active vault changed during sync".to_string());
        }
        let root = host.active_vault_path()?;
        let engine = Engine::vault();
        let files = ContentAddressedStore::new(root.clone())
            .with_in_flight(InFlightAssets::process())
            .with_check(&IMAGES_CLASS, images::check_synced_image)
            .with_check(&RECORDINGS_CLASS, recordings::check_synced_recording)
            .with_check(&ARTWORK_CLASS, managed_artwork::check_synced_artwork)
            .with_check(
                &ICON_CLASS,
                crate::projects::icons::check_synced_project_icon,
            )
            .with_check(
                &PROFILE_CLASS,
                crate::profile_images::check_synced_profile_image,
            )
            .with_check(&PAGE_ICONS_CLASS, page_icons::check_synced_page_icon)
            .with_check(&PAGE_COVERS_CLASS, page_covers::check_synced_page_cover)
            .with_check(&FILES_CLASS, files::check_synced_notes_file)
            .with_check(
                &ATTACHMENTS_CLASS,
                crate::chat::sync::check_synced_attachment,
            );
        files
            .remove_stale_staging(engine.manifest().asset_classes(), STALE_STAGING_AGE)
            .map_err(|error| error.describe())?;
        Ok(Self {
            host: host.clone(),
            files,
            root,
            engine,
        })
    }
}

impl<H: SyncHost> AssetStore for ActiveVaultAssets<H> {
    fn holds(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        self.files.holds(asset)
    }

    fn presence(&self, asset: &AssetRef) -> Result<bool, AssetStoreError> {
        self.files.presence(asset)
    }

    fn read_chunk(
        &self,
        asset: &AssetRef,
        offset: u32,
        max_len: usize,
    ) -> Result<Vec<u8>, AssetStoreError> {
        self.files.read_chunk(asset, offset, max_len)
    }

    fn stage(&self, asset: &AssetRef) -> Result<StagedAsset, AssetStoreError> {
        self.files.stage(asset)
    }

    fn commit(&self, staged: StagedAsset) -> Result<(), AssetStoreError> {
        let class_name = staged.asset().class().name;
        let Some((_, class)) = self.engine.manifest().asset_class(class_name) else {
            return Err(AssetStoreError::Failed(format!(
                "asset class {class_name} is not registered"
            )));
        };
        let root = self
            .host
            .replicated_asset_path()
            .map_err(AssetStoreError::Failed)?;
        if *root != *self.root {
            return Err(AssetStoreError::Failed(
                "the active vault changed during sync".to_string(),
            ));
        }
        self.files.commit(staged)?;
        drop(root);
        let tables = self.engine.asset_tables(class);
        self.host
            .emit_applied(tables.into_iter().map(str::to_string).collect());
        Ok(())
    }
}
