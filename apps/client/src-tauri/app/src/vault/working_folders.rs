//! Shorthands that resolve the project working-folder state of an app handle.

use tauri::Runtime;

#[cfg(desktop)]
pub use ganbaru_working_folders::ProjectWorkingFolderBindingState;
pub use ganbaru_working_folders::WorkingFolderDeviceScope;

pub fn read_active_working_folder_scope<R: Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<WorkingFolderDeviceScope, String> {
    super::access(app)?.working_folder_scope()
}

pub fn update_active_working_folder_scope<R: Runtime, T>(
    app: &tauri::AppHandle<R>,
    update: impl FnOnce(&mut WorkingFolderDeviceScope) -> Result<T, String>,
) -> Result<T, String> {
    super::access(app)?.update_working_folder_scope(update)
}
