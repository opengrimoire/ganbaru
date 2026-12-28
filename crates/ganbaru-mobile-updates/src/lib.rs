//! Verified in-app updates for direct Android APK installs of Ganbaru.
//!
//! An update downloads the exact versioned universal APK and the release's checksum manifest
//! from GitHub, checks the manifest's signature against the committed package repository key
//! and the APK's SHA-256 against the manifest, and then hands the APK to Android's
//! `PackageInstaller`, which also checks the package name, version, and signing certificate. Phones
//! that refuse such install sessions get Android's own install screen for the same verified file.
//! Store builds leave this crate out entirely.

mod checksums;
mod error;
#[cfg(target_os = "android")]
mod mobile;
mod openpgp;
mod release;
mod version;

use serde::{Deserialize, Serialize};

pub use checksums::{ChecksumError, ChecksumManifest, to_hex};
pub use error::{UpdateError, UpdateErrorCode};
#[cfg(target_os = "android")]
pub use mobile::{MobileUpdates, MobileUpdatesExt};
pub use openpgp::{PACKAGE_REPOSITORY_KEY, PublicKey, SignatureError, verify_detached};
pub use release::{
    ReleaseAssets, ReleaseUrlError, build_release_repository, follow_redirect,
    is_release_download_url, release_assets,
};
pub use version::ReleaseVersion;

#[cfg(target_os = "android")]
use tauri::Manager;
use tauri::{Runtime, plugin::TauriPlugin};

/// The largest checksum manifest a release may publish.
pub const MAX_CHECKSUM_MANIFEST_BYTES: u64 = 64 * 1024;

/// The largest manifest signature a release may publish.
pub const MAX_CHECKSUM_SIGNATURE_BYTES: u64 = 16 * 1024;

/// The largest APK an update downloads. Universal APKs are a few hundred MiB.
pub const MAX_APK_BYTES: u64 = 1024 * 1024 * 1024;

/// Progress of one update, streamed to the frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateEvent {
    /// Android's "Install unknown apps" settings page is open for Ganbaru.
    Permission,
    /// The APK is downloading.
    #[serde(rename_all = "camelCase")]
    Download {
        /// Bytes received so far.
        received_bytes: u64,
        /// The full size, when the server reported it.
        total_bytes: Option<u64>,
    },
    /// The signature and checksum are being checked.
    Verifying,
    /// Android is installing, or waiting for the person to confirm.
    Installing,
}

/// The system notification that offers a newer version, in the person's language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateNotice {
    /// The offered version. Each version is posted once.
    pub version: String,
    pub title: String,
    pub body: String,
    /// The name of its notification channel in Android's settings.
    pub channel_name: String,
    /// The description of its notification channel in Android's settings.
    pub channel_description: String,
}

/// How an update that did not fail ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallOutcome {
    /// Android installed the update. The process usually ends before this is reported.
    Installed,
    /// The person declined the installation.
    Cancelled,
}

/// Check that `requested` is a release version newer than the installed `installed` version.
pub fn target_version(installed: &str, requested: &str) -> Result<ReleaseVersion, UpdateError> {
    let requested = ReleaseVersion::parse(requested).ok_or_else(|| {
        UpdateError::new(
            UpdateErrorCode::InvalidVersion,
            "the update version is malformed",
        )
    })?;
    let installed = ReleaseVersion::parse(installed).ok_or_else(|| {
        UpdateError::new(
            UpdateErrorCode::Unavailable,
            "the installed version is not a release version",
        )
    })?;
    if requested <= installed {
        return Err(UpdateError::new(
            UpdateErrorCode::InvalidVersion,
            "the update version is not newer than the installed one",
        ));
    }
    Ok(requested)
}

/// Verify a release's checksum manifest against its signature by `key` and return the SHA-256
/// the manifest lists for `apk_name`.
pub fn verified_apk_digest(
    key: &PublicKey,
    manifest: &[u8],
    signature: &[u8],
    apk_name: &str,
    now_unix_seconds: u64,
) -> Result<[u8; 32], UpdateError> {
    let verification = |message: String| UpdateError::new(UpdateErrorCode::Verification, message);
    let signature = std::str::from_utf8(signature)
        .map_err(|_| verification("the manifest signature is not text".to_owned()))?;
    verify_detached(key, manifest, signature, now_unix_seconds)
        .map_err(|error| verification(error.to_string()))?;
    let manifest =
        ChecksumManifest::parse(manifest).map_err(|error| verification(error.to_string()))?;
    manifest
        .digest_for(apk_name)
        .copied()
        .map_err(|error| verification(error.to_string()))
}

/// The committed package repository key.
pub fn package_repository_key() -> Result<PublicKey, UpdateError> {
    PublicKey::from_armored(PACKAGE_REPOSITORY_KEY).map_err(|error| {
        UpdateError::new(
            UpdateErrorCode::Verification,
            format!("the package repository key is unusable: {error}"),
        )
    })
}

/// Initialize the native APK updater.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = tauri::plugin::Builder::new("mobile-updates");

    #[cfg(target_os = "android")]
    let builder = builder.setup(|app, api| {
        let updates = mobile::init(app, api)?;
        app.manage(updates);
        Ok(())
    });

    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_MANIFEST: &[u8] = include_bytes!("../fixtures/release-SHA256SUMS");
    const RELEASE_SIGNATURE: &[u8] = include_bytes!("../fixtures/release-SHA256SUMS.asc");
    const TEST_KEY: &str = include_str!("../fixtures/test-key.asc");
    const TEST_MANIFEST: &[u8] = include_bytes!("../fixtures/test-SHA256SUMS");
    const TEST_SIGNATURE: &[u8] = include_bytes!("../fixtures/test-SHA256SUMS.asc");
    const NOW: u64 = 1_796_400_000;

    #[test]
    fn returns_the_signed_digest_of_the_requested_apk() {
        let digest = verified_apk_digest(
            &package_repository_key().unwrap(),
            RELEASE_MANIFEST,
            RELEASE_SIGNATURE,
            "Ganbaru_0.1.13_android_universal.apk",
            NOW,
        )
        .unwrap();
        assert_eq!(
            to_hex(&digest),
            "874aa430b0d84fe8e40c63a30064122f370eae142202b4e81d19716199a1845a"
        );
    }

    #[test]
    fn refuses_a_manifest_signed_by_another_key() {
        let error = verified_apk_digest(
            &package_repository_key().unwrap(),
            TEST_MANIFEST,
            TEST_SIGNATURE,
            "Ganbaru_9.9.9_android_universal.apk",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, UpdateErrorCode::Verification);
        let own_key = PublicKey::from_armored(TEST_KEY).unwrap();
        assert!(
            verified_apk_digest(
                &own_key,
                TEST_MANIFEST,
                TEST_SIGNATURE,
                "Ganbaru_9.9.9_android_universal.apk",
                NOW,
            )
            .is_ok()
        );
    }

    #[test]
    fn refuses_an_apk_the_signed_manifest_does_not_list() {
        let error = verified_apk_digest(
            &package_repository_key().unwrap(),
            RELEASE_MANIFEST,
            RELEASE_SIGNATURE,
            "Ganbaru_0.1.14_android_universal.apk",
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, UpdateErrorCode::Verification);
    }

    #[test]
    fn requires_a_newer_release_version() {
        assert_eq!(
            target_version("0.1.13", "0.1.14").unwrap().as_str(),
            "0.1.14"
        );
        assert_eq!(
            target_version("0.1.13", "0.2.0-beta.1").unwrap().as_str(),
            "0.2.0-beta.1"
        );
        for requested in [
            "0.1.13",
            "0.1.12",
            "0.1.13-beta",
            "",
            "0.1.14/../x",
            "app-v0.1.14",
        ] {
            assert_eq!(
                target_version("0.1.13", requested).unwrap_err().code,
                UpdateErrorCode::InvalidVersion,
                "{requested:?}"
            );
        }
        assert_eq!(
            target_version("dev", "0.1.14").unwrap_err().code,
            UpdateErrorCode::Unavailable
        );
    }

    #[test]
    fn serializes_events_and_errors_for_the_frontend() {
        fn to_json<T: Serialize>(value: &T) -> String {
            serde_json::to_string(value).expect("serializes")
        }
        assert_eq!(
            to_json(&UpdateEvent::Download {
                received_bytes: 5,
                total_bytes: Some(10)
            }),
            r#"{"kind":"download","receivedBytes":5,"totalBytes":10}"#
        );
        assert_eq!(to_json(&UpdateEvent::Verifying), r#"{"kind":"verifying"}"#);
        assert_eq!(to_json(&InstallOutcome::Cancelled), r#""cancelled""#);
        assert_eq!(
            to_json(&UpdateError::new(UpdateErrorCode::PackageMismatch, "x")),
            r#"{"code":"packageMismatch","message":"x"}"#
        );
    }
}
