//! Device-local persistence of project working-folder state.

use super::VaultAccess;
use ganbaru_working_folders::{
    WORKING_FOLDER_DEVICE_STATE_SCHEMA_VERSION, WorkingFolderDeviceScope,
};

impl VaultAccess {
    /// The working-folder state of this device in the active vault.
    pub fn working_folder_scope(&self) -> Result<WorkingFolderDeviceScope, String> {
        let vault_id = self.vault_id()?;
        let device_id = self.device_id()?;
        let state = self.app_state()?;
        Ok(state
            .project_working_folders
            .scope(&vault_id, &device_id)
            .cloned()
            .unwrap_or_default())
    }

    /// Changes the working-folder state of this device in the active vault.
    pub fn update_working_folder_scope<T>(
        &self,
        update: impl FnOnce(&mut WorkingFolderDeviceScope) -> Result<T, String>,
    ) -> Result<T, String> {
        let vault_id = self.vault_id()?;
        let device_id = self.device_id()?;
        self.update_app_state(|state| {
            if state.project_working_folders.schema_version
                != WORKING_FOLDER_DEVICE_STATE_SCHEMA_VERSION
            {
                return Err("project working-folder device state is unsupported".to_string());
            }
            update(
                state
                    .project_working_folders
                    .scope_mut(&vault_id, &device_id),
            )
        })
    }
}
