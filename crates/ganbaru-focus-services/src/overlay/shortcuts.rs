//! GNOME shortcuts that would leave an open overlay: capture, disable, record, and restore.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::system_command::{fixed_command_output, fixed_command_status};

fn gsettings_get(schema: &str, key: &str) -> Option<String> {
    fixed_command_output("gsettings", &["get", schema, key], 4096)
        .ok()
        .map(|stdout| stdout.trim().to_string())
}

fn gsettings_set(schema: &str, key: &str, value: &str) -> Result<(), String> {
    if !is_allowed_gsettings_restore_target(schema, key) {
        return Err(format!(
            "refusing to write unknown gsettings key {schema} {key}"
        ));
    }
    if !is_valid_shortcut_restore_value(value) {
        return Err(format!(
            "refusing to write invalid gsettings value for {schema} {key}"
        ));
    }
    if fixed_command_status("gsettings", &["set", schema, key, value]) {
        Ok(())
    } else {
        Err(format!("gsettings set {schema} {key} failed"))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedShortcuts {
    overlay_key: String,
    dock_hotkeys: String,
    /// `(schema, key, original_value)` for every disabled keybinding.
    disabled: Vec<(String, String, String)>,
}

/// Ends the helper that restores the shortcuts when the app ends first. Dropping it without a call
/// makes the helper restore them.
pub type StopWatcher = Box<dyn FnOnce() + Send>;

/// The disabled shortcuts of one open overlay.
pub struct ShortcutRestoreCleanup {
    saved: SavedShortcuts,
    path: PathBuf,
    stop_watcher: Option<StopWatcher>,
}

impl ShortcutRestoreCleanup {
    /// Restores the shortcuts and stops the watcher. When the live values cannot be confirmed,
    /// the record stays for the next overlay or launch.
    pub fn restore(self) -> Result<(), String> {
        let lock = lock_restore_record(&self.path);
        if let Err(err) = &lock {
            eprintln!("restoring GNOME shortcuts without the record lock: {err}");
        }
        let restored = restore_until_live(&self.saved);
        if restored.is_ok() {
            clear_shortcut_restore(&self.path);
        }
        if let Some(stop_watcher) = self.stop_watcher {
            stop_watcher();
        }
        restored
    }
}

/// File name of the restore record in the device configuration folder.
pub const SHORTCUT_RESTORE_FILE: &str = "gnome-shortcuts-restore.json";
const SHORTCUT_RESTORE_LOCK_FILE: &str = "gnome-shortcuts-restore.lock";
/// Longest wait for another process to finish with the restore record.
const SHORTCUT_RESTORE_LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const SHORTCUT_RESTORE_LOCK_POLL: Duration = Duration::from_millis(20);
const SHORTCUT_RESTORE_ATTEMPTS: u32 = 3;
const SHORTCUT_RESTORE_RETRY_DELAY: Duration = Duration::from_millis(250);
const SHORTCUT_RESTORE_UNUSABLE_FILE: &str = "gnome-shortcuts-restore.unusable.json";
const SHORTCUT_RESTORE_MAX_BYTES: u64 = 256 * 1024;
const SHORTCUT_RESTORE_VALUE_MAX_BYTES: usize = 2048;
const SHORTCUT_RESTORE_DISABLED_MAX_ITEMS: usize = 512;
const GNOME_KEYBINDING_SCHEMAS: [&str; 4] = [
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.shell.keybindings",
    "org.gnome.mutter.keybindings",
    "org.gnome.settings-daemon.plugins.media-keys",
];
const GNOME_SPECIAL_RESTORE_KEYS: [(&str, &str); 2] = [
    ("org.gnome.mutter", "overlay-key"),
    ("org.gnome.shell.extensions.dash-to-dock", "hot-keys"),
];

fn gsettings_list_recursively(schema: &str) -> Result<Vec<(String, String)>, String> {
    if !is_known_keybinding_schema(schema) {
        return Err(format!("unknown gsettings schema {schema}"));
    }
    let stdout = fixed_command_output("gsettings", &["list-recursively", schema], 64 * 1024)?;
    let mut result = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(3, ' ');
        let _schema = parts.next();
        let key = match parts.next() {
            Some(k) => k.to_string(),
            None => continue,
        };
        let value = match parts.next() {
            Some(v) => v.to_string(),
            None => continue,
        };
        result.push((key, value));
    }
    Ok(result)
}

fn is_known_keybinding_schema(schema: &str) -> bool {
    GNOME_KEYBINDING_SCHEMAS.contains(&schema)
}

fn is_allowed_gsettings_restore_target(schema: &str, key: &str) -> bool {
    GNOME_SPECIAL_RESTORE_KEYS.contains(&(schema, key))
        || (is_known_keybinding_schema(schema) && is_valid_gsettings_key_name(key))
}

fn is_valid_gsettings_key_name(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn is_valid_shortcut_restore_value(value: &str) -> bool {
    !value.as_bytes().contains(&0) && value.len() <= SHORTCUT_RESTORE_VALUE_MAX_BYTES
}

fn current_shortcut_schema_keys() -> Result<HashMap<String, HashSet<String>>, String> {
    let mut keys = HashMap::new();
    for schema in GNOME_KEYBINDING_SCHEMAS {
        let schema_keys = gsettings_list_recursively(schema)?
            .into_iter()
            .map(|(key, _)| key)
            .collect::<HashSet<_>>();
        keys.insert(schema.to_string(), schema_keys);
    }
    Ok(keys)
}

fn validate_saved_shortcuts(
    saved: &SavedShortcuts,
    known_keys: &HashMap<String, HashSet<String>>,
) -> Result<(), String> {
    if !is_valid_shortcut_restore_value(&saved.overlay_key) {
        return Err("invalid GNOME overlay key restore value".to_string());
    }
    if !is_valid_shortcut_restore_value(&saved.dock_hotkeys) {
        return Err("invalid GNOME dock hotkeys restore value".to_string());
    }
    if saved.disabled.len() > SHORTCUT_RESTORE_DISABLED_MAX_ITEMS {
        return Err("GNOME shortcut restore file has too many disabled keys".to_string());
    }
    for (schema, key, value) in &saved.disabled {
        if !is_known_keybinding_schema(schema) {
            return Err(format!("unknown GNOME shortcut schema {schema}"));
        }
        if !is_valid_gsettings_key_name(key) {
            return Err(format!("invalid GNOME shortcut key name {key}"));
        }
        if !known_keys
            .get(schema)
            .is_some_and(|schema_keys| schema_keys.contains(key))
        {
            return Err(format!("unknown GNOME shortcut key {schema} {key}"));
        }
        if !is_valid_shortcut_restore_value(value) {
            return Err(format!(
                "invalid GNOME shortcut restore value for {schema} {key}"
            ));
        }
    }
    Ok(())
}

fn write_owner_only_file(path: &Path, contents: &str) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    options.mode(0o600);

    let mut file = options.open(path).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut file, contents.as_bytes()).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn read_saved_shortcuts_file(path: &Path) -> Result<SavedShortcuts, String> {
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if metadata.len() > SHORTCUT_RESTORE_MAX_BYTES {
        return Err("GNOME shortcut restore file is too large".to_string());
    }
    let json = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Reads the pending restore file left by an unfinished overlay session.
///
/// Returns `Ok(None)` when no file exists. A file that cannot be read,
/// parsed, or validated is moved aside so the original shortcut values it may
/// hold stay recoverable by hand, and the error is returned.
fn load_pending_restore(
    path: &Path,
    known_keys: &HashMap<String, HashSet<String>>,
) -> Result<Option<SavedShortcuts>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let saved = read_saved_shortcuts_file(path)
        .and_then(|saved| validate_saved_shortcuts(&saved, known_keys).map(|()| saved));
    match saved {
        Ok(saved) => Ok(Some(saved)),
        Err(err) => {
            set_restore_file_aside(path, &err);
            Err(err)
        }
    }
}

/// Path that keeps the most recent unusable restore file for manual recovery.
fn unusable_restore_path(path: &Path) -> PathBuf {
    path.with_file_name(SHORTCUT_RESTORE_UNUSABLE_FILE)
}

fn set_restore_file_aside(path: &Path, reason: &str) {
    let aside = unusable_restore_path(path);
    match std::fs::rename(path, &aside) {
        Ok(()) => eprintln!(
            "GNOME shortcut restore file could not be used ({reason}); kept it at {}",
            aside.display()
        ),
        Err(err) => {
            eprintln!("GNOME shortcut restore file could not be used ({reason}) or moved: {err}")
        }
    }
}

/// Combines originals recorded by an unfinished session with a fresh capture.
///
/// Recorded originals win, because the live values for those keys may already
/// be the disabled placeholders. Keys captured now but missing from the record
/// are added so they are restored too.
fn merge_pending_originals(pending: SavedShortcuts, captured: SavedShortcuts) -> SavedShortcuts {
    let mut disabled = pending.disabled;
    let recorded = disabled
        .iter()
        .map(|(schema, key, _)| (schema.clone(), key.clone()))
        .collect::<HashSet<_>>();
    disabled.extend(
        captured
            .disabled
            .into_iter()
            .filter(|(schema, key, _)| !recorded.contains(&(schema.clone(), key.clone()))),
    );
    SavedShortcuts {
        overlay_key: pending.overlay_key,
        dock_hotkeys: pending.dock_hotkeys,
        disabled,
    }
}

impl SavedShortcuts {
    fn capture() -> Self {
        let mut disabled = Vec::new();

        for schema in GNOME_KEYBINDING_SCHEMAS {
            let Ok(entries) = gsettings_list_recursively(schema) else {
                continue;
            };
            for (key, value) in entries {
                if value.contains("Super") || value.contains("<Alt>") {
                    disabled.push((schema.to_string(), key.clone(), value));
                }
            }
        }

        let overlay_key =
            gsettings_get("org.gnome.mutter", "overlay-key").unwrap_or_else(|| "'Super_L'".into());

        let dock_hotkeys = gsettings_get("org.gnome.shell.extensions.dash-to-dock", "hot-keys")
            .unwrap_or_else(|| "true".into());

        Self {
            overlay_key,
            dock_hotkeys,
            disabled,
        }
    }

    fn disable(&self) {
        for (schema, key, _) in &self.disabled {
            if let Err(err) = gsettings_set(schema, key, "['']") {
                eprintln!("failed to disable GNOME shortcut {schema} {key}: {err}");
            }
        }
        if let Err(err) = gsettings_set("org.gnome.mutter", "overlay-key", "") {
            eprintln!("failed to disable GNOME overlay key: {err}");
        }
        if let Err(err) = gsettings_set(
            "org.gnome.shell.extensions.dash-to-dock",
            "hot-keys",
            "false",
        ) {
            eprintln!("failed to disable GNOME dock hotkeys: {err}");
        }
    }

    /// Records the user's shortcuts at `path` before the overlay disables them.
    ///
    /// A restore file left by an unfinished session holds the real originals,
    /// so it is reused instead of being overwritten by a capture of the
    /// already disabled values.
    fn capture_and_record(path: &Path) -> Result<Self, String> {
        let known_keys = current_shortcut_schema_keys()?;
        let captured = Self::capture();
        let saved = match load_pending_restore(path, &known_keys) {
            Ok(Some(pending)) => merge_pending_originals(pending, captured),
            Ok(None) | Err(_) => captured,
        };
        validate_saved_shortcuts(&saved, &known_keys)?;
        persist_shortcut_restore(path, &saved)?;
        Ok(saved)
    }
}

/// Serializes every process that changes shortcuts through the record at `path`: this app, its
/// watcher, and a relaunched app. The lock ends when the returned file is dropped.
fn lock_restore_record(path: &Path) -> Result<std::fs::File, String> {
    lock_restore_record_within(path, SHORTCUT_RESTORE_LOCK_TIMEOUT)
}

fn lock_restore_record_within(path: &Path, timeout: Duration) -> Result<std::fs::File, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_file_name(SHORTCUT_RESTORE_LOCK_FILE))
        .map_err(|e| format!("open the GNOME shortcut restore lock: {e}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(SHORTCUT_RESTORE_LOCK_POLL);
            }
            Err(err) => return Err(format!("lock the GNOME shortcut restore record: {err}")),
        }
    }
}

fn persist_shortcut_restore(path: &Path, saved: &SavedShortcuts) -> Result<(), String> {
    let temporary_path = path.with_extension("json.tmp");
    let json = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    write_owner_only_file(&temporary_path, &json)?;
    std::fs::rename(&temporary_path, path).map_err(|e| e.to_string())?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn restore_shortcuts(saved: &SavedShortcuts) {
    if let Err(err) = gsettings_set("org.gnome.mutter", "overlay-key", &saved.overlay_key) {
        eprintln!("failed to restore GNOME overlay key: {err}");
    }
    if let Err(err) = gsettings_set(
        "org.gnome.shell.extensions.dash-to-dock",
        "hot-keys",
        &saved.dock_hotkeys,
    ) {
        eprintln!("failed to restore GNOME dock hotkeys: {err}");
    }
    for (schema, key, value) in &saved.disabled {
        if let Err(err) = gsettings_set(schema, key, value) {
            eprintln!("failed to restore GNOME shortcut {schema} {key}: {err}");
        }
    }
}

/// Applies the recorded shortcuts until the live settings match them.
///
/// `gsettings set` succeeds even when the settings service drops the write, which happens while a
/// session ends, so only a read decides whether the record is still needed.
fn restore_until_live(saved: &SavedShortcuts) -> Result<(), String> {
    for attempt in 0..SHORTCUT_RESTORE_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(SHORTCUT_RESTORE_RETRY_DELAY);
        }
        restore_shortcuts(saved);
        let overlay_key = gsettings_get("org.gnome.mutter", "overlay-key");
        let live = GNOME_KEYBINDING_SCHEMAS
            .iter()
            .filter_map(|schema| {
                let entries = gsettings_list_recursively(schema).ok()?;
                Some((schema.to_string(), entries.into_iter().collect()))
            })
            .collect();
        if recorded_shortcuts_are_live(saved, overlay_key.as_deref(), &live) {
            return Ok(());
        }
    }
    Err("GNOME shortcuts did not return to their recorded values".to_string())
}

/// Whether the overlay key and every recorded keybinding hold their recorded values. The dock
/// setting is left out because its extension may not be installed.
fn recorded_shortcuts_are_live(
    saved: &SavedShortcuts,
    overlay_key: Option<&str>,
    live: &HashMap<String, HashMap<String, String>>,
) -> bool {
    overlay_key == Some(saved.overlay_key.as_str())
        && saved.disabled.iter().all(|(schema, key, value)| {
            live.get(schema).and_then(|keys| keys.get(key)) == Some(value)
        })
}

fn clear_shortcut_restore(path: &Path) {
    if path.exists() {
        if let Err(err) = std::fs::remove_file(path) {
            eprintln!("failed to clear GNOME shortcut restore file: {err}");
        }
    }
}

/// Records and disables the shortcuts that would leave the overlay. The record lives at `path`, and
/// `start_watcher` starts the helper that restores the shortcuts if the app ends first.
pub fn disable_overlay_shortcuts(
    path: PathBuf,
    start_watcher: impl FnOnce(&Path) -> Result<StopWatcher, String>,
) -> Result<ShortcutRestoreCleanup, String> {
    let _lock = lock_restore_record(&path)?;
    let saved = SavedShortcuts::capture_and_record(&path)?;
    let stop_watcher = start_watcher(&path)
        .inspect_err(|err| {
            eprintln!("GNOME shortcuts will only be restored by the app itself: {err}");
        })
        .ok();
    saved.disable();
    Ok(ShortcutRestoreCleanup {
        saved,
        path,
        stop_watcher,
    })
}

/// Applies the restore record at `path` and removes it, or does nothing when no record exists.
pub fn restore_recorded_shortcuts(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let _lock = lock_restore_record(path)?;
    let known_keys = current_shortcut_schema_keys()?;
    let Some(saved) = load_pending_restore(path, &known_keys)? else {
        return Ok(());
    };
    restore_until_live(&saved)?;
    clear_shortcut_restore(path);
    Ok(())
}

#[cfg(test)]
mod tests;
