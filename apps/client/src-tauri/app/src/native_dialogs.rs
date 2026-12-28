//! Runs blocking native file dialogs off the async runtime and keeps at most one open at a time.
//!
//! Every native file dialog (open, open folder, or save) first takes the process-wide
//! [`FileDialogClaim`]. A request made while another file dialog is open gets no claim and
//! behaves as if the user canceled it, so repeated presses on a picker button never stack
//! several file managers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

/// Whether a native file dialog is open anywhere in this process.
static FILE_DIALOG_OPEN: AtomicBool = AtomicBool::new(false);

/// Proof that the caller holds the single native file dialog slot. Dropping it frees the slot,
/// so hold it until the dialog has closed, including on error paths.
#[must_use = "the file dialog slot is released as soon as the claim is dropped"]
pub(crate) struct FileDialogClaim {
    _private: (),
}

impl Drop for FileDialogClaim {
    fn drop(&mut self) {
        FILE_DIALOG_OPEN.store(false, Ordering::Release);
    }
}

/// Takes the native file dialog slot, or returns `None` when another file dialog is open.
///
/// Callback pickers move the claim into their callback so it drops when the dialog reports
/// its result.
pub(crate) fn claim_file_dialog() -> Option<FileDialogClaim> {
    FILE_DIALOG_OPEN
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .ok()
        .map(|_| FileDialogClaim { _private: () })
}

/// Shows a blocking native file dialog on the current thread while holding the file dialog
/// slot. Returns `None`, the canceled result, when another file dialog is already open.
///
/// Call it only from a blocking thread or a synchronous context.
pub(crate) fn with_file_dialog<T>(dialog: impl FnOnce() -> Option<T>) -> Option<T> {
    let _claim = claim_file_dialog()?;
    dialog()
}

/// Shows a blocking native file dialog on a blocking thread while holding the file dialog
/// slot. Returns `Ok(None)`, the canceled result, without opening anything when another file
/// dialog is already open.
pub(crate) async fn on_file_dialog_thread<T: Send + 'static>(
    dialog: impl FnOnce() -> Option<T> + Send + 'static,
) -> Result<Option<T>, String> {
    let Some(claim) = claim_file_dialog() else {
        return Ok(None);
    };
    on_dialog_thread(move || {
        let _claim = claim;
        dialog()
    })
    .await
}

/// Waits for a native dialog on a blocking thread, so an open dialog never holds an async
/// runtime worker that other commands need.
pub(crate) async fn on_dialog_thread<T: Send + 'static>(
    dialog: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(dialog)
        .await
        .map_err(|error| format!("native dialog failed: {error}"))
}

/// Asks for one image file with one of `extensions`, starting in the user's pictures folder.
/// `None` when the user canceled.
pub(crate) async fn pick_image_file<R: Runtime>(
    app: &AppHandle<R>,
    title: impl Into<String>,
    extensions: &[&str],
) -> Result<Option<PathBuf>, String> {
    let mut picker = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter("Image", extensions);
    if let Some(directory) = app.path().picture_dir().ok().filter(|path| path.is_dir()) {
        picker = picker.set_directory(directory);
    }
    let picked = on_file_dialog_thread(move || picker.blocking_pick_file()).await?;
    picked
        .map(|path| {
            path.into_path()
                .map_err(|error| format!("selected path is not a local file: {error}"))
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::{claim_file_dialog, with_file_dialog};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Calls that wait for the user to close a native dialog.
    const BLOCKING_DIALOG_CALLS: &[&str] = &[
        ".blocking_pick_file()",
        ".blocking_pick_files()",
        ".blocking_pick_folder()",
        ".blocking_pick_folders()",
        ".blocking_save_file()",
    ];
    /// Calls that open a native file dialog and report its result to a callback.
    const CALLBACK_DIALOG_CALLS: &[&str] = &[
        ".pick_file(",
        ".pick_files(",
        ".pick_folder(",
        ".pick_folders(",
        ".save_file(",
    ];
    /// Calls that move their closure onto a blocking thread.
    const BLOCKING_THREAD_CALLS: &[&str] = &[
        "spawn_blocking(",
        "on_dialog_thread(",
        "on_file_dialog_thread(",
        "blocking(",
    ];
    /// Calls that take the single native file dialog slot.
    const FILE_DIALOG_GATES: &[&str] = &[
        "claim_file_dialog(",
        "with_file_dialog(",
        "on_file_dialog_thread(",
    ];

    fn rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).expect("read source directory") {
            let path = entry.expect("read source entry").path();
            if path.is_dir() {
                rust_sources(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }

    /// The row of the nearest function header at or above `index`.
    fn enclosing_function(lines: &[&str], index: usize) -> Option<usize> {
        (0..=index).rev().find(|&row| {
            let trimmed = lines[row].trim_start();
            trimmed.contains("fn ") && !trimmed.starts_with("//")
        })
    }

    /// Whether the function starting at `start` is compiled only for iOS, where this module is
    /// not built.
    fn is_ios_function(lines: &[&str], start: usize) -> bool {
        start > 0
            && lines[start.saturating_sub(4)..start]
                .iter()
                .any(|line| line.contains("target_os = \"ios\""))
    }

    fn mentions_any(lines: &[&str], calls: &[&str]) -> bool {
        lines
            .iter()
            .any(|line| calls.iter().any(|call| line.contains(call)))
    }

    /// Lists blocking dialog calls whose nearest enclosing function is `async` without a hop to
    /// a blocking thread in between.
    fn dialogs_on_async_workers(source: &str) -> Vec<usize> {
        let lines: Vec<&str> = source.lines().collect();
        let mut findings = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            if !BLOCKING_DIALOG_CALLS.iter().any(|call| line.contains(call)) {
                continue;
            }
            let Some(start) = enclosing_function(&lines, index) else {
                continue;
            };
            let hops = mentions_any(&lines[start..=index], BLOCKING_THREAD_CALLS);
            if lines[start].contains("async fn") && !hops && !is_ios_function(&lines, start) {
                findings.push(index + 1);
            }
        }
        findings
    }

    /// Lists blocking or callback file dialog calls without a file dialog claim between their
    /// nearest enclosing function header and the call.
    fn ungated_file_dialogs(source: &str) -> Vec<usize> {
        let lines: Vec<&str> = source.lines().collect();
        let mut findings = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let opens_dialog = BLOCKING_DIALOG_CALLS
                .iter()
                .chain(CALLBACK_DIALOG_CALLS)
                .any(|call| line.contains(call));
            if !opens_dialog || line.trim_start().starts_with("//") {
                continue;
            }
            let start = enclosing_function(&lines, index).unwrap_or(0);
            if !mentions_any(&lines[start..=index], FILE_DIALOG_GATES)
                && !is_ios_function(&lines, start)
            {
                findings.push(index + 1);
            }
        }
        findings
    }

    /// Runs `scan` over every app source except this file and lists its findings.
    fn scan_app_sources(scan: fn(&str) -> Vec<usize>) -> Vec<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let scanner = root.join("native_dialogs.rs");
        let mut sources = Vec::new();
        rust_sources(&root, &mut sources);
        assert!(sources.contains(&scanner), "the scan reads the app sources");
        let mut findings = Vec::new();
        for path in sources.into_iter().filter(|path| *path != scanner) {
            let source = fs::read_to_string(&path).expect("read Rust source");
            for line in scan(&source) {
                findings.push(format!("{}:{line}", path.display()));
            }
        }
        findings
    }

    #[test]
    fn the_scan_flags_a_dialog_awaited_on_an_async_worker() {
        let blocking = "pub async fn pick(app: AppHandle) {\n    app.dialog().file().blocking_pick_file();\n}\n";
        let moved = "pub async fn pick(app: AppHandle) {\n    on_dialog_thread(move || app.dialog().file().blocking_pick_file()).await;\n}\n";
        let gated = "pub async fn pick(app: AppHandle) {\n    on_file_dialog_thread(move || app.dialog().file().blocking_pick_file()).await;\n}\n";
        let synchronous =
            "fn pick(app: &AppHandle) {\n    app.dialog().file().blocking_save_file();\n}\n";

        assert_eq!(dialogs_on_async_workers(blocking), vec![2]);
        assert!(dialogs_on_async_workers(moved).is_empty());
        assert!(dialogs_on_async_workers(gated).is_empty());
        assert!(dialogs_on_async_workers(synchronous).is_empty());
    }

    #[test]
    fn the_scan_flags_a_file_dialog_opened_without_the_gate() {
        let blocking = "pub async fn pick(app: AppHandle) {\n    on_dialog_thread(move || app.dialog().file().blocking_pick_file()).await;\n}\n";
        let callback = "async fn pick(app: &AppHandle) {\n    let picker = app.dialog().file();\n    picker.pick_folder(move |path| {\n        let _ = tx.try_send(path);\n    });\n}\n";
        let gated_blocking = "fn pick(picker: FileDialogBuilder) {\n    with_file_dialog(|| picker.blocking_save_file());\n}\n";
        let gated_thread = "pub async fn pick(app: AppHandle) {\n    on_file_dialog_thread(move || app.dialog().file().blocking_pick_files()).await;\n}\n";
        let gated_callback = "async fn pick(app: &AppHandle) {\n    let Some(claim) = claim_file_dialog() else {\n        return Ok(None);\n    };\n    picker.pick_files(move |paths| {\n        drop(claim);\n    });\n}\n";

        assert_eq!(ungated_file_dialogs(blocking), vec![2]);
        assert_eq!(ungated_file_dialogs(callback), vec![3]);
        assert!(ungated_file_dialogs(gated_blocking).is_empty());
        assert!(ungated_file_dialogs(gated_thread).is_empty());
        assert!(ungated_file_dialogs(gated_callback).is_empty());
    }

    #[test]
    fn no_async_command_waits_for_a_native_dialog_on_a_runtime_worker() {
        let findings = scan_app_sources(dialogs_on_async_workers);
        assert!(findings.is_empty(), "{findings:#?}");
    }

    #[test]
    fn every_native_file_dialog_takes_the_single_dialog_slot() {
        let findings = scan_app_sources(ungated_file_dialogs);
        assert!(findings.is_empty(), "{findings:#?}");
    }

    /// The slot is process-wide, so this is the only test that claims it.
    #[test]
    fn one_file_dialog_claim_is_held_at_a_time_and_released_on_drop() {
        let first = claim_file_dialog().expect("the slot starts free");
        assert!(claim_file_dialog().is_none(), "a second claim waits");
        assert_eq!(
            with_file_dialog(|| Some("opened")),
            None,
            "a busy slot returns the canceled result without showing a dialog"
        );
        drop(first);

        let mut opened = false;
        assert_eq!(
            with_file_dialog(|| {
                opened = true;
                assert!(claim_file_dialog().is_none(), "the slot is held while open");
                Some("picked")
            }),
            Some("picked")
        );
        assert!(opened);
        let released = claim_file_dialog().expect("closing the dialog frees the slot");
        drop(released);

        let panicked = std::panic::catch_unwind(|| {
            with_file_dialog::<()>(|| panic!("dialog failed"));
        });
        assert!(panicked.is_err());
        assert!(
            claim_file_dialog().is_some(),
            "a failing dialog still frees the slot"
        );
    }
}
