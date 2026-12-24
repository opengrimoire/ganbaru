//! The error contract shared by the updater and the frontend.

use serde::Serialize;

/// Why an APK update did not finish, as a stable code the frontend maps to localized copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateErrorCode {
    /// This build cannot update itself (a store or debug build, or a platform without it).
    Unavailable,
    /// Another update is already running.
    Busy,
    /// The requested version is malformed or not newer than the installed one.
    InvalidVersion,
    /// The person did not allow Ganbaru to install apps.
    PermissionDenied,
    /// A download failed or was refused.
    Network,
    /// The device could not store the download.
    Storage,
    /// The checksum manifest, its signature, or the APK digest did not verify.
    Verification,
    /// The APK is for another app, another version, or is signed by another key.
    PackageMismatch,
    /// Android refused or failed the installation.
    InstallFailed,
}

/// A failed update with a stable code and an English diagnostic message for logs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdateError {
    /// The stable error code.
    pub code: UpdateErrorCode,
    /// A diagnostic message; the frontend shows localized copy for the code instead.
    pub message: String,
}

impl UpdateError {
    /// Create an error from a code and a diagnostic message.
    pub fn new(code: UpdateErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for UpdateError {}
