//! Finding the helper program and the models of this installation.

use std::path::{Path, PathBuf};

use crate::{DETECTION_MODEL_FILE, SpeechModel, VOICE_MODEL_FILE};

#[cfg(windows)]
const HELPER_FILE_NAME: &str = "ganbaru-dictation.exe";
#[cfg(not(windows))]
const HELPER_FILE_NAME: &str = "ganbaru-dictation";
/// Folder that holds the models beside the bundled helper.
const MODEL_FOLDER_NAME: &str = "dictation";

/// The helper program and the folder with its models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Installation {
    pub program: PathBuf,
    pub models: PathBuf,
}

/// Finds the installation of the running app: the one Cargo built beside a development app, or the
/// bundled one.
pub(crate) fn installation() -> Result<Installation, String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("locate the app: {error}"))?;
    let folder = executable
        .parent()
        .ok_or_else(|| "the app has no parent folder".to_string())?;
    candidates(folder)
        .into_iter()
        .find(is_complete)
        .ok_or_else(|| "this build does not include speech recognition".to_string())
}

fn candidates(folder: &Path) -> Vec<Installation> {
    let mut candidates = Vec::new();
    if cfg!(debug_assertions) {
        candidates.push(Installation {
            program: folder.join(HELPER_FILE_NAME),
            models: Path::new(env!("CARGO_MANIFEST_DIR")).join("models"),
        });
    }
    // An AppImage mounts the same `usr` tree the packages install.
    #[cfg(target_os = "linux")]
    if let Some(prefix) = folder.parent() {
        let library = prefix.join("lib/ganbaru");
        candidates.push(Installation {
            program: library.join(HELPER_FILE_NAME),
            models: library.join(MODEL_FOLDER_NAME),
        });
    }
    #[cfg(not(target_os = "linux"))]
    candidates.push(Installation {
        program: folder.join(MODEL_FOLDER_NAME).join(HELPER_FILE_NAME),
        models: folder.join(MODEL_FOLDER_NAME),
    });
    candidates
}

fn is_complete(installation: &Installation) -> bool {
    installation.program.is_file()
        && [
            SpeechModel::included().file().as_str(),
            DETECTION_MODEL_FILE,
            VOICE_MODEL_FILE,
        ]
        .iter()
        .all(|file| installation.models.join(file).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn packages_keep_the_helper_and_models_under_the_library_folder() {
        let installed = candidates(Path::new("/usr/bin"));
        assert!(installed.contains(&Installation {
            program: "/usr/lib/ganbaru/ganbaru-dictation".into(),
            models: "/usr/lib/ganbaru/dictation".into(),
        }));
    }

    #[test]
    fn an_installation_without_its_files_is_not_offered() {
        assert!(!is_complete(&Installation {
            program: "/nonexistent/ganbaru-dictation".into(),
            models: "/nonexistent/dictation".into(),
        }));
    }
}
