//! Kernel confinement shared by agent providers.
//!
//! Organizational agents and the commands they run start under the `ganbaru-sandbox` helper
//! when the device has one that the kernel enforces. This module locates that helper once per
//! app run and holds the pieces every provider builds its policies from: the confined command
//! policy, the toolchain homes a confined command uses in place, the Git metadata guard, and
//! the refusals a provider reports when it cannot be confined.

use crate::models::*;
use ganbaru_sandbox::SandboxHelper;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod git_guard;
mod shell;
mod terminal;
#[cfg(test)]
mod tests;
mod toolchains;

pub(crate) use git_guard::{GIT_METADATA_CHANGED_CODE, GitMetadataGuard};
pub(crate) use shell::ShellSandbox;

/// Files every confined process may write without reaching user data.
pub(crate) const DEVICE_WRITE: &[&str] = &["/dev/null"];
/// Prefix of the private temporary directory of one confined process.
pub(crate) const CONFINED_TEMPORARY_PREFIX: &str = "ganbaru-confined-";

/// The sandbox helper of this installation, when it is present and the kernel enforces a
/// policy; checked once per app run.
///
/// Off Linux there is no helper, so this is always `None`.
pub(crate) fn sandbox_helper() -> Option<&'static SandboxHelper> {
    static HELPER: OnceLock<Option<SandboxHelper>> = OnceLock::new();
    HELPER.get_or_init(locate_enforcing_helper).as_ref()
}

#[cfg(target_os = "linux")]
fn locate_enforcing_helper() -> Option<SandboxHelper> {
    let helper = SandboxHelper::locate().ok()?;
    ganbaru_sandbox::probe(&helper).ok()?;
    Some(helper)
}

#[cfg(not(target_os = "linux"))]
fn locate_enforcing_helper() -> Option<SandboxHelper> {
    None
}

/// The entries of `paths` that `exists` accepts.
pub(crate) fn existing_paths(paths: &[&str], exists: &impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    paths
        .iter()
        .map(PathBuf::from)
        .filter(|path| exists(path))
        .collect()
}

/// The refusal of a folder launch when the device has no enforcing helper.
pub(crate) fn sandbox_unavailable_error(provider: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        format!(
            "{provider} needs the Ganbaru sandbox to work in a folder, and it is unavailable on \
             this device"
        ),
        false,
    )
}

/// The refusal of a launch whose policy could not be built.
pub(crate) fn sandbox_policy_error(provider: &str) -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        format!("Ganbaru could not prepare the sandbox for this {provider} session"),
        false,
    )
}
