//! Installs the browser extension from the app: writes the bundled extension to a stable device
//! folder the person loads as an unpacked extension, and registers the native messaging host in
//! every supported browser that has run on this device.
//!
//! The written extension carries a manifest `key`, which fixes the id a browser gives it, so the
//! host registration can allow that id before the extension is loaded.

use base64::Engine as _;
use ganbaru_atomic_files::{FileAccess, write_file_atomically};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::{Manager, Runtime};

#[cfg(test)]
mod tests;

/// Development builds keep their own config folder, so they use their own host and extension.
const DEVELOPMENT_IDENTIFIER_SUFFIX: &str = ".dev";
#[cfg(not(windows))]
const HOST_FILE_NAME: &str = "ganbaru-native-messaging";
#[cfg(windows)]
const HOST_FILE_NAME: &str = "ganbaru-native-messaging.exe";
/// Host installed by the Linux packages, which the package manager keeps current in place.
#[cfg(target_os = "linux")]
const PACKAGED_HOST_PATH: &str = "/usr/lib/ganbaru/ganbaru-native-messaging";
/// Folder beside the Windows executable that holds the bundled host.
#[cfg(windows)]
const BUNDLED_HOST_FOLDER: &str = "native-host";
#[cfg(not(windows))]
const LAUNCHER_FILE_NAME: &str = "launch-host.sh";
#[cfg(windows)]
const LAUNCHER_FILE_NAME: &str = "launch-host.bat";
/// Written by a browser on its first run, so a profile folder that only another program created
/// does not count as a browser.
const BROWSER_STATE_FILE_NAME: &str = "Local State";
const HOST_CONFIG_FILE_NAME: &str = "host-config.js";
const MANIFEST_FILE_NAME: &str = "manifest.json";

/// Serializes installs, so the startup refresh and a screen never write the same files at once.
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

macro_rules! extension_files {
    ($($name:literal),+ $(,)?) => {
        &[$((
            $name,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../../extensions/chromium/",
                $name
            )) as &[u8],
        )),+]
    };
}

/// Every file a browser loads from `extensions/chromium`.
pub(super) const EXTENSION_FILES: &[(&str, &[u8])] = extension_files![
    "active-usage.js",
    "background.js",
    "blocked-view.js",
    "blocked.css",
    "blocked.html",
    "blocked.js",
    "host-config.js",
    "icons/icon-128.png",
    "icons/icon-16.png",
    "icons/icon-24.png",
    "icons/icon-32.png",
    "icons/icon-48.png",
    "icons/icon-64.png",
    "manifest.json",
    "messages.js",
    "music-access.js",
    "music-player.js",
    "music-tab.js",
    "page-url.js",
    "page-values.js",
    "popup-view.js",
    "popup.css",
    "popup.html",
    "popup.js",
    "spotify-dom.js",
    "spotify-page.js",
    "spotify-player.js",
    "spotify-tab.js",
    "tab-focus.js",
    "theme.css",
    "youtube-page.js",
    "youtube-player.js",
    "youtube-tab.js",
];

/// One extension and host pair. The app and its development build use different ones, so both can
/// be connected to the same browser.
pub(super) struct ExtensionTarget {
    pub(super) name: &'static str,
    pub(super) host_name: &'static str,
    /// Public key that fixes the extension id. The private half was discarded, since an unpacked
    /// extension is never signed.
    pub(super) public_key: &'static str,
}

pub(super) const APP_TARGET: ExtensionTarget = ExtensionTarget {
    name: "Ganbaru",
    host_name: "org.opengrimoire.ganbaru.distractions",
    public_key: "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAt86e1pKGnBJeA8DBa8nube5KBFZfCDmPSqJ0CC2ONSBc5+gESzw4umHTtjlvOBUcWrEJatj4bBnaxIJa/HioiS6oAlpBYML3wRlzDVE2CxyzteRhAFZRlwimajbWePQ2ywqUEiSpKlY3y8nKy9eTXUYRAYLxnqnBzHflfPMdfqecgZZkU5jfffan0bhN4RCKUNKZwHr+Eg+uHNzxO43HZRv3PpGWdXRoW+Qkxl89fazIH7FK3s7FqeSjajYsrY+i2deDzo1PQgWb0LrKT2qPYItixtLiTnai/rjgu7p+OQIA/JdOn8u5UusRYIwHTaCXYex/a0Z0uYXRcngL51SXmwIDAQAB",
};

pub(super) const DEVELOPMENT_TARGET: ExtensionTarget = ExtensionTarget {
    name: "Ganbaru Dev",
    host_name: "org.opengrimoire.ganbaru.distractions_dev",
    public_key: "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA2UN5q36Ri98JR5up1rA1YhQHJ4w20AuZvi2NwjTFnXKvDIGVezwnR3Yjq4+wD6KhtZmTM39mIqj6wEw5Ng/jSj5gS8HQMaiBnpzEurbrxaNgRo2jZYqbqrFGupFM/TQ25YkfHdcky2GDNE8quDO898qtilnkqnvBqM9bp1oyTakNvgy0mQzBMlBNaAdeGKGFEZxkY2Rgi3R9jVxTkYq2w1CZi5VFjzsZnT420VEZCS1VhkfqxCJ4dYkvxFMC2UhJ+PldxuvTi2bI+nN48EUYM0qpuxOkF3EUlwopDysv6Lf3TWw9kcl5oa87d0FBDPQfbpKXculadkjVM1tAnkKyGQIDAQAB",
};

/// The extension and host pair of the app build with `identifier`.
pub(super) fn target_for(identifier: &str) -> &'static ExtensionTarget {
    if identifier.ends_with(DEVELOPMENT_IDENTIFIER_SUFFIX) {
        &DEVELOPMENT_TARGET
    } else {
        &APP_TARGET
    }
}

/// The id a Chromium browser gives an extension with `public_key`: the first half of the key's
/// SHA-256 digest, with each hexadecimal digit written as a letter from `a` to `p`.
pub(super) fn extension_id(public_key: &str) -> Result<String, String> {
    let der = base64::engine::general_purpose::STANDARD
        .decode(public_key)
        .map_err(|error| format!("decode the extension key: {error}"))?;
    Ok(Sha256::digest(der)
        .iter()
        .take(16)
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .map(|digit| char::from(b'a' + digit))
        .collect())
}

/// A supported browser and where it keeps its profiles and host registrations.
pub(super) struct Browser {
    pub(super) name: &'static str,
    /// Profile folder under the browser base folder.
    pub(super) profile_folder: &'static str,
    /// Key under `HKEY_CURRENT_USER` that holds the browser's host registrations.
    #[cfg(windows)]
    registry_key: &'static str,
}

#[cfg(target_os = "linux")]
pub(super) const BROWSERS: &[Browser] = &[
    Browser {
        name: "Google Chrome",
        profile_folder: "google-chrome",
    },
    Browser {
        name: "Chromium",
        profile_folder: "chromium",
    },
    Browser {
        name: "Brave",
        profile_folder: "BraveSoftware/Brave-Browser",
    },
    Browser {
        name: "Microsoft Edge",
        profile_folder: "microsoft-edge",
    },
];

#[cfg(target_os = "macos")]
pub(super) const BROWSERS: &[Browser] = &[
    Browser {
        name: "Google Chrome",
        profile_folder: "Google/Chrome",
    },
    Browser {
        name: "Chromium",
        profile_folder: "Chromium",
    },
    Browser {
        name: "Brave",
        profile_folder: "BraveSoftware/Brave-Browser",
    },
    Browser {
        name: "Microsoft Edge",
        profile_folder: "Microsoft Edge",
    },
];

#[cfg(windows)]
pub(super) const BROWSERS: &[Browser] = &[
    Browser {
        name: "Google Chrome",
        profile_folder: "Google\\Chrome\\User Data",
        registry_key: "Software\\Google\\Chrome",
    },
    Browser {
        name: "Chromium",
        profile_folder: "Chromium\\User Data",
        registry_key: "Software\\Chromium",
    },
    Browser {
        name: "Brave",
        profile_folder: "BraveSoftware\\Brave-Browser\\User Data",
        registry_key: "Software\\BraveSoftware\\Brave-Browser",
    },
    Browser {
        name: "Microsoft Edge",
        profile_folder: "Microsoft\\Edge\\User Data",
        registry_key: "Software\\Microsoft\\Edge",
    },
];

/// The browsers that have run with a profile under `base`.
pub(super) fn installed_browsers(base: &Path) -> Vec<&'static Browser> {
    BROWSERS
        .iter()
        .filter(|browser| {
            base.join(browser.profile_folder)
                .join(BROWSER_STATE_FILE_NAME)
                .is_file()
        })
        .collect()
}

/// The contents `target` writes for the bundled file `name`.
pub(super) fn extension_file_contents(
    target: &ExtensionTarget,
    name: &str,
    bundled: &[u8],
) -> Result<Vec<u8>, String> {
    match name {
        MANIFEST_FILE_NAME => {
            let mut manifest: Value = serde_json::from_slice(bundled)
                .map_err(|error| format!("read the bundled extension manifest: {error}"))?;
            manifest["name"] = json!(target.name);
            manifest["action"]["default_title"] = json!(target.name);
            manifest["key"] = json!(target.public_key);
            pretty_json(&manifest)
        }
        HOST_CONFIG_FILE_NAME => {
            Ok(format!("export const HOST_NAME = {};\n", json!(target.host_name)).into_bytes())
        }
        _ => Ok(bundled.to_vec()),
    }
}

fn pretty_json(value: &Value) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Replaces `path` when its contents differ, creating its folder, so a repeated install leaves
/// files a browser is reading alone.
fn write_if_changed(path: &Path, contents: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|current| current == contents) {
        return Ok(());
    }
    let failed = |error: std::io::Error| format!("write {}: {error}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    write_file_atomically(path, contents, FileAccess::Default).map_err(failed)
}

/// Writes `contents` like [`write_if_changed`] and lets the owner run the file.
fn write_executable(path: &Path, contents: &[u8]) -> Result<(), String> {
    write_if_changed(path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| format!("make {} executable: {error}", path.display()))?;
    }
    Ok(())
}

/// Writes the extension `target` loads into `folder`.
pub(super) fn write_extension(target: &ExtensionTarget, folder: &Path) -> Result<(), String> {
    for (name, bundled) in EXTENSION_FILES {
        let contents = extension_file_contents(target, name, bundled)?;
        write_if_changed(&folder.join(name), &contents)?;
    }
    Ok(())
}

/// The host that came with this app: the one Cargo built beside a development app, or the
/// bundled one.
fn bundled_host() -> Result<PathBuf, String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("locate the app: {error}"))?;
    let folder = executable
        .parent()
        .ok_or_else(|| "the app has no parent folder".to_string())?;
    let mut candidates = Vec::new();
    if cfg!(debug_assertions) {
        candidates.push(folder.join(HOST_FILE_NAME));
    }
    // An AppImage mounts the same `usr` tree the packages install.
    #[cfg(target_os = "linux")]
    if let Some(prefix) = folder.parent() {
        candidates.push(prefix.join("lib/ganbaru").join(HOST_FILE_NAME));
    }
    #[cfg(windows)]
    candidates.push(folder.join(BUNDLED_HOST_FOLDER).join(HOST_FILE_NAME));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| "this build does not include the browser connection program".to_string())
}

/// Whether browsers can run `host` where it is. An AppImage unmounts its files when it closes, and
/// a Windows update cannot replace a program that a browser is running, so those are copied.
fn host_runs_in_place(host: &Path) -> bool {
    #[cfg(target_os = "linux")]
    if host == Path::new(PACKAGED_HOST_PATH) {
        return true;
    }
    cfg!(debug_assertions)
        && host
            .parent()
            .is_some_and(|folder| folder.ends_with("debug"))
}

/// Copies `host` into `folder` under a name with its digest, so a new version never replaces a
/// file that a browser is running, and removes the copies no browser is running.
pub(super) fn copy_host(host: &Path, folder: &Path) -> Result<PathBuf, String> {
    let contents =
        std::fs::read(host).map_err(|error| format!("read {}: {error}", host.display()))?;
    let digest: String = Sha256::digest(&contents)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let name = format!("{digest}-{HOST_FILE_NAME}");
    let copy = folder.join(&name);
    write_executable(&copy, &contents)?;
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let stale = entry.file_name().to_str().is_some_and(|other| {
                other != name && other.ends_with(&format!("-{HOST_FILE_NAME}"))
            });
            if stale {
                // Windows refuses to remove a running program; the next install retries.
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(copy)
}

/// The script browsers start, which binds `host` to the config folder of this app build.
#[cfg(not(windows))]
pub(super) fn launcher_contents(
    target: &ExtensionTarget,
    host: &Path,
    config_dir: &Path,
) -> Result<String, String> {
    let quoted = |path: &Path| -> Result<String, String> {
        let text = path
            .to_str()
            .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))?;
        Ok(format!("'{}'", text.replace('\'', "'\\''")))
    };
    Ok(format!(
        "#!/bin/sh\nexport GANBARU_CONFIG_DIR={}\nexport GANBARU_NATIVE_HOST_NAME='{}'\nexec {} \"$@\"\n",
        quoted(config_dir)?,
        target.host_name,
        quoted(host)?,
    ))
}

/// The script browsers start, which binds `host` to the config folder of this app build. Batch
/// files are read in the console code page, so user folders are named through variables and the
/// script's own folder instead of their text.
#[cfg(windows)]
pub(super) fn launcher_contents(
    target: &ExtensionTarget,
    host: &Path,
    config_dir: &Path,
) -> Result<String, String> {
    let file_name = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .ok_or_else(|| format!("{} has no readable name", path.display()))
    };
    let host = if host_runs_in_place(host) {
        host.display().to_string()
    } else {
        format!("%~dp0{}", file_name(host)?)
    };
    Ok(format!(
        "@echo off\r\nset \"GANBARU_CONFIG_DIR=%APPDATA%\\{}\"\r\nset \"GANBARU_NATIVE_HOST_NAME={}\"\r\n\"{host}\" %*\r\n",
        file_name(config_dir)?,
        target.host_name,
    ))
}

/// The host manifest for `target`. Extensions that `existing` already allows stay allowed, so an
/// extension loaded from a source checkout keeps its connection.
pub(super) fn host_manifest(
    target: &ExtensionTarget,
    launcher: &Path,
    existing: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut origins = vec![format!(
        "chrome-extension://{}/",
        extension_id(target.public_key)?
    )];
    let kept = existing
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .and_then(|manifest| manifest.get("allowed_origins")?.as_array().cloned())
        .unwrap_or_default();
    for origin in kept.iter().filter_map(Value::as_str) {
        if is_extension_origin(origin) && !origins.iter().any(|known| known == origin) {
            origins.push(origin.to_string());
        }
    }
    let launcher = launcher
        .to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8", launcher.display()))?;
    pretty_json(&json!({
        "name": target.host_name,
        "description": "Ganbaru browser extension connection",
        "path": launcher,
        "type": "stdio",
        "allowed_origins": origins,
    }))
}

fn is_extension_origin(origin: &str) -> bool {
    origin
        .strip_prefix("chrome-extension://")
        .and_then(|rest| rest.strip_suffix('/'))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte)))
}

/// Registers the host with `browser`, whose profile is under `browser_base`.
#[cfg(not(windows))]
pub(super) fn register_host(
    target: &ExtensionTarget,
    browser: &Browser,
    browser_base: &Path,
    launcher: &Path,
    _host_folder: &Path,
) -> Result<(), String> {
    let path = browser_base
        .join(browser.profile_folder)
        .join("NativeMessagingHosts")
        .join(format!("{}.json", target.host_name));
    let existing = std::fs::read(&path).ok();
    write_if_changed(
        &path,
        &host_manifest(target, launcher, existing.as_deref())?,
    )
}

/// Registers the host with `browser` through the current user's registry, which points at one
/// manifest in `host_folder` that every browser shares.
#[cfg(windows)]
pub(super) fn register_host(
    target: &ExtensionTarget,
    browser: &Browser,
    _browser_base: &Path,
    launcher: &Path,
    host_folder: &Path,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;

    /// Keeps a console window from flashing over the app.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let path = host_folder.join(format!("{}.json", target.host_name));
    let existing = std::fs::read(&path).ok();
    write_if_changed(
        &path,
        &host_manifest(target, launcher, existing.as_deref())?,
    )?;
    let output = std::process::Command::new("reg.exe")
        .arg("add")
        .arg(format!(
            "HKCU\\{}\\NativeMessagingHosts\\{}",
            browser.registry_key, target.host_name
        ))
        .args(["/ve", "/t", "REG_SZ", "/d"])
        .arg(&path)
        .arg("/f")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| format!("register with {}: {error}", browser.name))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "register with {}: {}",
            browser.name,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// What the install steps need once the app's part is done.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserExtensionInstall {
    /// Folder the person loads as an unpacked extension.
    extension_folder: String,
    /// Names of the browsers on this device that can connect.
    browsers: Vec<&'static str>,
}

fn install_folder<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|folder| folder.join("browser-extension"))
        .map_err(|error| error.to_string())
}

fn extension_folder<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, String> {
    Ok(install_folder(app)?.join("extension"))
}

fn install<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<BrowserExtensionInstall, String> {
    let _guard = INSTALL_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let target = target_for(&app.config().identifier);
    let paths = app.path();
    let config_dir = paths.app_config_dir().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let browser_base = paths.local_data_dir().map_err(|error| error.to_string())?;
    #[cfg(not(windows))]
    let browser_base = paths.config_dir().map_err(|error| error.to_string())?;

    let extension = extension_folder(app)?;
    write_extension(target, &extension)?;

    let host_folder = install_folder(app)?.join("host");
    let bundled = bundled_host()?;
    let host = if host_runs_in_place(&bundled) {
        bundled
    } else {
        copy_host(&bundled, &host_folder)?
    };
    let launcher = host_folder.join(LAUNCHER_FILE_NAME);
    write_executable(
        &launcher,
        launcher_contents(target, &host, &config_dir)?.as_bytes(),
    )?;

    let browsers = installed_browsers(&browser_base);
    for browser in &browsers {
        register_host(target, browser, &browser_base, &launcher, &host_folder)?;
    }
    Ok(BrowserExtensionInstall {
        extension_folder: extension
            .to_str()
            .ok_or_else(|| format!("{} is not valid UTF-8", extension.display()))?
            .to_string(),
        browsers: browsers.iter().map(|browser| browser.name).collect(),
    })
}

/// Brings an extension installed from the app up to date with this version. Devices where nobody
/// opened the install steps are left alone.
pub(crate) fn refresh_installed<R: Runtime>(app: &tauri::AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let installed =
            extension_folder(&app).is_ok_and(|folder| folder.join(MANIFEST_FILE_NAME).is_file());
        if !installed {
            return;
        }
        if let Err(error) = install(&app) {
            eprintln!("the browser extension is not refreshed: {error}");
        }
    });
}

/// Places the extension on this device and registers its host with the installed browsers, which
/// leaves only loading the folder in the browser. Safe to repeat.
#[tauri::command]
pub async fn distractions_install_browser_extension(
    app: tauri::AppHandle,
) -> Result<BrowserExtensionInstall, String> {
    tauri::async_runtime::spawn_blocking(move || install(&app))
        .await
        .map_err(|error| error.to_string())?
}

/// Opens the folder that holds the extension folder, so the person can drag the latter into a browser.
#[tauri::command]
pub fn distractions_reveal_browser_extension(app: tauri::AppHandle) -> Result<(), String> {
    crate::vault::reveal_folder(&install_folder(&app)?)
}
