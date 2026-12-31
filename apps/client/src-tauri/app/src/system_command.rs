//! The executable that starts the app again, and the bounded system commands of the app.

#[cfg(target_os = "macos")]
pub(crate) use ganbaru_focus_services::system_command::fixed_command_output;

/// Executable that starts the app again: the AppImage file when the app runs from one, because its
/// mounted contents go away with the app, and `fallback` otherwise.
pub(crate) fn relaunch_target_path(fallback: &std::path::Path) -> std::path::PathBuf {
    #[cfg(target_os = "linux")]
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        let candidate = std::path::PathBuf::from(appimage);
        if is_valid_relaunch_target(&candidate) {
            return candidate;
        }
    }
    fallback.to_path_buf()
}

/// Whether `path` names a file that can be started again from any folder.
pub(crate) fn is_valid_relaunch_target(path: &std::path::Path) -> bool {
    path.is_absolute() && path.file_name().is_some() && path.exists()
}
