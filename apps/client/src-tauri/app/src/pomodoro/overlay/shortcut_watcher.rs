//! Helper process that restores GNOME shortcuts when the app ends while an overlay is open.
//!
//! The app cannot restore anything after a crash or a forced kill, so it starts its own
//! executable in this mode before it disables shortcuts and keeps the write end of the helper's
//! standard input open. The system closes that pipe when the app ends for any reason, and the
//! helper then applies the restore record. A normal overlay close restores the shortcuts in the
//! app and stops the helper.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use ganbaru_chat_providers::process::systemd_scope::scope_launcher;

use ganbaru_focus_services::overlay::shortcuts::{
    SHORTCUT_RESTORE_FILE, restore_recorded_shortcuts,
};

/// Selects the helper mode and carries the absolute path of the restore record.
const WATCHED_RECORD_ENV: &str = "GANBARU_SHORTCUT_RESTORE_WATCH";
/// The running executable, which stays usable after an update or a rebuild replaces its file.
const RUNNING_EXECUTABLE: &str = "/proc/self/exe";

/// A running helper. Dropping it without [`ShortcutWatcher::stop`] closes its pipe, which makes
/// it restore the recorded shortcuts.
pub(super) struct ShortcutWatcher {
    child: Child,
}

impl ShortcutWatcher {
    /// Starts the helper for the restore record at `record`.
    pub(super) fn start(record: &Path) -> Result<Self, String> {
        let child = watcher_command()
            .env(WATCHED_RECORD_ENV, record)
            .stdin(Stdio::piped())
            // The app's output may close with the app, and writing to it would then end the helper.
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ctrl+C in a terminal reaches the whole foreground process group.
            .process_group(0)
            .spawn()
            .map_err(|error| format!("start the shortcut watcher: {error}"))?;
        Ok(Self { child })
    }

    /// Ends the helper before it can act, once the app has restored the shortcuts itself.
    pub(super) fn stop(mut self) {
        if let Err(error) = self.child.kill() {
            eprintln!("failed to stop the shortcut watcher: {error}");
        }
        if let Err(error) = self.child.wait() {
            eprintln!("failed to reap the shortcut watcher: {error}");
        }
    }
}

/// Command that starts the app executable, in its own systemd scope when the device supports it,
/// because a memory-pressure kill ends every process in the app's cgroup.
fn watcher_command() -> Command {
    let target = std::env::current_exe()
        .map(|executable| crate::system_command::relaunch_target_path(&executable))
        .ok()
        .filter(|target| target.is_file());
    match (target, scope_launcher()) {
        (Some(target), Some(launcher)) => {
            let mut command = Command::new(&launcher.runner);
            command
                .args(["--user", "--scope", "--quiet", "--collect", "--"])
                .arg(target);
            command
        }
        (Some(target), None) => Command::new(target),
        (None, _) => Command::new(RUNNING_EXECUTABLE),
    }
}

/// Runs the helper mode when this process was started for it, and reports whether it was.
pub(crate) fn run_if_requested() -> bool {
    let Some(raw) = std::env::var_os(WATCHED_RECORD_ENV) else {
        return false;
    };
    if let Some(record) = watched_record(raw) {
        // A read error means the pipe is unusable, which is handled like the end of the app.
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        // Standard error is closed here. A record that could not be applied stays for next launch.
        let _ = restore_recorded_shortcuts(&record);
    }
    true
}

/// Accepts only an absolute path to a file with the restore record's name.
pub(super) fn watched_record(raw: OsString) -> Option<PathBuf> {
    let path = PathBuf::from(raw);
    (path.is_absolute()
        && path
            .file_name()
            .is_some_and(|name| name == SHORTCUT_RESTORE_FILE))
    .then_some(path)
}
