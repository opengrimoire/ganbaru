//! The Android side of APK updates: downloads through the native plugin, verification in Rust,
//! and installation through `PackageInstaller` or Android's install screen.

use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use ring::digest;
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Manager, Runtime,
    ipc::{Channel, InvokeResponseBody},
    plugin::{PluginApi, PluginHandle, mobile::PluginInvokeError},
};
use url::Url;

use crate::{
    InstallOutcome, MAX_APK_BYTES, MAX_CHECKSUM_MANIFEST_BYTES, MAX_CHECKSUM_SIGNATURE_BYTES,
    UpdateError, UpdateErrorCode, UpdateEvent, UpdateNotice, build_release_repository,
    follow_redirect, is_release_download_url, package_repository_key, release_assets,
    target_version, to_hex, verified_apk_digest,
};

const PLUGIN_IDENTIFIER: &str = "org.opengrimoire.ganbaru.mobile.updates";
const MANIFEST_FILE: &str = "SHA256SUMS";
const SIGNATURE_FILE: &str = "SHA256SUMS.asc";
const APK_FILE: &str = "update.apk";
const HASH_CHUNK_BYTES: usize = 1024 * 1024;
/// Downloads whose progress nobody shows.
const NO_PROGRESS: Option<fn(UpdateEvent)> = None;

/// The native APK updater, managed as Tauri state.
pub struct MobileUpdates<R: Runtime> {
    handle: PluginHandle<R>,
    busy: AtomicBool,
}

pub(crate) fn init<R: Runtime, C: serde::de::DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> Result<MobileUpdates<R>, Box<dyn std::error::Error>> {
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "MobileUpdatesPlugin")?;
    Ok(MobileUpdates {
        handle,
        busy: AtomicBool::new(false),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    debuggable: bool,
    can_request_package_installs: bool,
}

#[derive(Deserialize)]
struct GrantResponse {
    granted: bool,
}

#[derive(Deserialize)]
struct NoticeTapResponse {
    tapped: bool,
}

#[derive(Deserialize)]
struct PrepareResponse {
    directory: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FetchRequest<'a> {
    url: &'a str,
    destination_path: &'a str,
    max_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<Channel>,
}

#[derive(Deserialize)]
struct FetchResponse {
    redirect: Option<String>,
    bytes: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchProgress {
    received: u64,
    total: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallRequest<'a> {
    path: &'a str,
    sha256: &'a str,
    version_name: &'a str,
    max_bytes: u64,
}

#[derive(Deserialize)]
struct InstallResponse {
    outcome: NativeOutcome,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum NativeOutcome {
    Installed,
    Cancelled,
}

/// Marks the updater busy for one attempt and clears the mark when dropped.
struct BusyGuard<'a>(&'a AtomicBool);

impl<'a> BusyGuard<'a> {
    fn acquire(flag: &'a AtomicBool) -> Result<Self, UpdateError> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(flag))
            .map_err(|_| UpdateError::new(UpdateErrorCode::Busy, "an update is already running"))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<R: Runtime> MobileUpdates<R> {
    /// Whether this installation can update itself: a release build of the direct APK.
    pub async fn available(&self) -> bool {
        match self.status().await {
            Ok(status) => !status.debuggable,
            Err(error) => {
                eprintln!("APK update status is unavailable: {error}");
                false
            }
        }
    }

    /// Download, verify, and install release `requested` over the installed version.
    ///
    /// `on_event` receives progress. Downloaded files are deleted whenever the attempt ends
    /// with the process still running.
    pub async fn install_release(
        &self,
        installed: &str,
        requested: &str,
        on_event: impl Fn(UpdateEvent) + Send + Sync + Clone + 'static,
    ) -> Result<InstallOutcome, UpdateError> {
        let _busy = BusyGuard::acquire(&self.busy)?;
        let version = target_version(installed, requested)?;
        let assets = release_assets(build_release_repository(), &version)
            .map_err(|error| UpdateError::new(UpdateErrorCode::Unavailable, error.to_string()))?;
        let key = package_repository_key()?;

        let status = self.status().await?;
        if status.debuggable {
            return Err(UpdateError::new(
                UpdateErrorCode::Unavailable,
                "debug builds do not update from releases",
            ));
        }
        if !status.can_request_package_installs {
            on_event(UpdateEvent::Permission);
            if !self.request_install_permission().await? {
                return Err(UpdateError::new(
                    UpdateErrorCode::PermissionDenied,
                    "installing apps from Ganbaru is not allowed",
                ));
            }
        }

        let directory = self.prepare_downloads().await?;
        let result = async {
            let manifest_path = directory.join(MANIFEST_FILE);
            let signature_path = directory.join(SIGNATURE_FILE);
            let apk_path = directory.join(APK_FILE);
            self.download(
                &assets.checksums_url,
                &manifest_path,
                MAX_CHECKSUM_MANIFEST_BYTES,
                NO_PROGRESS,
            )
            .await?;
            self.download(
                &assets.signature_url,
                &signature_path,
                MAX_CHECKSUM_SIGNATURE_BYTES,
                NO_PROGRESS,
            )
            .await?;
            self.download(
                &assets.apk_url,
                &apk_path,
                MAX_APK_BYTES,
                Some(on_event.clone()),
            )
            .await?;

            on_event(UpdateEvent::Verifying);
            let apk_name = assets.apk_name.clone();
            let verify_path = apk_path.clone();
            let expected = tauri::async_runtime::spawn_blocking(move || {
                let manifest = read_bounded(&manifest_path, MAX_CHECKSUM_MANIFEST_BYTES)?;
                let signature = read_bounded(&signature_path, MAX_CHECKSUM_SIGNATURE_BYTES)?;
                let expected =
                    verified_apk_digest(&key, &manifest, &signature, &apk_name, unix_now())?;
                let actual = sha256_file(&verify_path, MAX_APK_BYTES)?;
                if actual != expected {
                    return Err(UpdateError::new(
                        UpdateErrorCode::Verification,
                        "the APK does not match the signed checksum",
                    ));
                }
                Ok(expected)
            })
            .await
            .map_err(|error| {
                UpdateError::new(
                    UpdateErrorCode::Storage,
                    format!("verification stopped: {error}"),
                )
            })??;

            on_event(UpdateEvent::Installing);
            self.install(&apk_path, &to_hex(&expected), version.as_str())
                .await
        }
        .await;

        if let Err(error) = std::fs::remove_dir_all(&directory)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("APK update downloads were not removed: {error}");
        }
        result
    }

    /// Post the notification that offers `notice.version`, in place of the one for an older version.
    ///
    /// A version is posted once, so the notification does not return after the person removes it.
    pub async fn post_notice(&self, notice: &UpdateNotice) -> Result<(), UpdateError> {
        self.handle
            .run_mobile_plugin_async::<serde::de::IgnoredAny>("postNotice", notice)
            .await
            .map(|_| ())
            .map_err(|error| native_error(error, UpdateErrorCode::Unavailable))
    }

    /// Remove the notification, since this build is the newest one.
    pub async fn clear_notice(&self) -> Result<(), UpdateError> {
        self.handle
            .run_mobile_plugin_async::<serde::de::IgnoredAny>("clearNotice", ())
            .await
            .map(|_| ())
            .map_err(|error| native_error(error, UpdateErrorCode::Unavailable))
    }

    /// Whether a tap on the notification opened the app since the last call.
    pub async fn take_notice_tap(&self) -> Result<bool, UpdateError> {
        self.handle
            .run_mobile_plugin_async::<NoticeTapResponse>("takeNoticeTap", ())
            .await
            .map(|response| response.tapped)
            .map_err(|error| native_error(error, UpdateErrorCode::Unavailable))
    }

    async fn status(&self) -> Result<StatusResponse, UpdateError> {
        self.handle
            .run_mobile_plugin_async("status", ())
            .await
            .map_err(|error| native_error(error, UpdateErrorCode::Unavailable))
    }

    async fn request_install_permission(&self) -> Result<bool, UpdateError> {
        self.handle
            .run_mobile_plugin_async::<GrantResponse>("openInstallPermissionSettings", ())
            .await
            .map(|response| response.granted)
            .map_err(|error| native_error(error, UpdateErrorCode::PermissionDenied))
    }

    async fn prepare_downloads(&self) -> Result<PathBuf, UpdateError> {
        let response: PrepareResponse = self
            .handle
            .run_mobile_plugin_async("prepareDownloads", ())
            .await
            .map_err(|error| native_error(error, UpdateErrorCode::Storage))?;
        let directory = PathBuf::from(response.directory);
        if !directory.is_absolute() {
            return Err(UpdateError::new(
                UpdateErrorCode::Storage,
                "the download folder is not an absolute path",
            ));
        }
        Ok(directory)
    }

    /// Download one release asset, following redirects to GitHub's asset hosts only.
    async fn download(
        &self,
        start: &Url,
        destination: &Path,
        max_bytes: u64,
        on_event: Option<impl Fn(UpdateEvent) + Send + Sync + 'static>,
    ) -> Result<u64, UpdateError> {
        let network = |message: String| UpdateError::new(UpdateErrorCode::Network, message);
        if !is_release_download_url(start) {
            return Err(network(format!("{start} is not a release asset URL")));
        }
        let destination = path_text(destination)?;
        // Each request gets its own channel; it carries progress only while that request runs.
        let on_event = on_event.map(std::sync::Arc::new);
        let mut url = start.clone();
        let mut redirects = 0;
        loop {
            let channel = on_event.clone().map(|on_event| {
                Channel::new(move |body: InvokeResponseBody| {
                    if let InvokeResponseBody::Json(json) = body
                        && let Ok(progress) = serde_json::from_str::<FetchProgress>(&json)
                    {
                        on_event(UpdateEvent::Download {
                            received_bytes: progress.received,
                            total_bytes: progress.total,
                        });
                    }
                    Ok(())
                })
            });
            let response: FetchResponse = self
                .handle
                .run_mobile_plugin_async(
                    "fetch",
                    FetchRequest {
                        url: url.as_str(),
                        destination_path: destination,
                        max_bytes,
                        channel,
                    },
                )
                .await
                .map_err(|error| native_error(error, UpdateErrorCode::Network))?;
            match (response.redirect, response.bytes) {
                (Some(location), None) => {
                    url = follow_redirect(&url, &location, redirects)
                        .map_err(|error| network(error.to_string()))?;
                    redirects += 1;
                }
                (None, Some(bytes)) if bytes <= max_bytes => return Ok(bytes),
                _ => return Err(network("the download response is malformed".to_owned())),
            }
        }
    }

    async fn install(
        &self,
        apk: &Path,
        sha256: &str,
        version_name: &str,
    ) -> Result<InstallOutcome, UpdateError> {
        let response: InstallResponse = self
            .handle
            .run_mobile_plugin_async(
                "install",
                InstallRequest {
                    path: path_text(apk)?,
                    sha256,
                    version_name,
                    max_bytes: MAX_APK_BYTES,
                },
            )
            .await
            .map_err(|error| native_error(error, UpdateErrorCode::InstallFailed))?;
        Ok(match response.outcome {
            NativeOutcome::Installed => InstallOutcome::Installed,
            NativeOutcome::Cancelled => InstallOutcome::Cancelled,
        })
    }
}

/// Access the native APK updater from managed Tauri state.
pub trait MobileUpdatesExt<R: Runtime> {
    /// The native APK updater.
    fn mobile_updates(&self) -> &MobileUpdates<R>;
}

impl<R: Runtime, T: Manager<R>> MobileUpdatesExt<R> for T {
    fn mobile_updates(&self) -> &MobileUpdates<R> {
        self.state::<MobileUpdates<R>>().inner()
    }
}

/// Map a native rejection to an update error, keeping the native code when it is a known one.
fn native_error(error: PluginInvokeError, fallback: UpdateErrorCode) -> UpdateError {
    match error {
        PluginInvokeError::InvokeRejected(response) => {
            let code = match response.code.as_deref() {
                Some("unavailable") => UpdateErrorCode::Unavailable,
                Some("busy") => UpdateErrorCode::Busy,
                Some("permissionDenied") => UpdateErrorCode::PermissionDenied,
                Some("network") => UpdateErrorCode::Network,
                Some("storage") => UpdateErrorCode::Storage,
                Some("verification") => UpdateErrorCode::Verification,
                Some("packageMismatch") => UpdateErrorCode::PackageMismatch,
                Some("installFailed") => UpdateErrorCode::InstallFailed,
                _ => fallback,
            };
            UpdateError::new(
                code,
                response
                    .message
                    .unwrap_or_else(|| "the native updater failed".to_owned()),
            )
        }
        other => UpdateError::new(fallback, other.to_string()),
    }
}

fn path_text(path: &Path) -> Result<&str, UpdateError> {
    path.to_str()
        .ok_or_else(|| UpdateError::new(UpdateErrorCode::Storage, "the download path is not UTF-8"))
}

fn storage_error(path: &Path, error: std::io::Error) -> UpdateError {
    UpdateError::new(
        UpdateErrorCode::Storage,
        format!("read {}: {error}", path.display()),
    )
}

fn read_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, UpdateError> {
    let file = File::open(path).map_err(|error| storage_error(path, error))?;
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| storage_error(path, error))?;
    if bytes.len() as u64 > max_bytes {
        return Err(UpdateError::new(
            UpdateErrorCode::Verification,
            format!("{} is larger than allowed", path.display()),
        ));
    }
    Ok(bytes)
}

fn sha256_file(path: &Path, max_bytes: u64) -> Result<[u8; 32], UpdateError> {
    let mut file = File::open(path).map_err(|error| storage_error(path, error))?;
    let mut context = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0_u8; HASH_CHUNK_BYTES];
    let mut total: u64 = 0;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| storage_error(path, error))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > max_bytes {
            return Err(UpdateError::new(
                UpdateErrorCode::Verification,
                "the APK is larger than allowed",
            ));
        }
        context.update(&buffer[..read]);
    }
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(context.finish().as_ref());
    Ok(digest)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
