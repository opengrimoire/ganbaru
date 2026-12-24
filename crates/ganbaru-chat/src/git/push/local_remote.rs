//! The commands Git runs on this device for a remote that is a local folder.
//!
//! Git clears `-c` values before it starts the local `receive-pack` or `upload-pack`, so the
//! values that silence the remote repository's hooks and programs are part of the command.

use super::super::GitFolder;
use super::super::hardened::{
    AUTOMATIC_MAINTENANCE_OFF, empty_hooks_directory, expand_home_path_blocking, path_from_bytes,
    repository_hook_names_blocking, shell_quote, working_tree_top_level_blocking,
};
use super::{GitPushTargetError, has_drive_prefix, is_local_push_url, url_scheme};
use crate::models::{ChatError, ChatErrorCode};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// Suffixes Git tries, in this order, to find the repository a local remote path names.
const REPOSITORY_SUFFIXES: [&str; 4] = ["/.git", "", ".git/.git", ".git"];

/// The `-c` options, quoted for the shell, that a command on a local remote carries.
pub(super) struct LocalRemote {
    options: String,
}

impl LocalRemote {
    /// Reads the hooks that the repository at `push_url` configures. Returns `None` for a
    /// remote that is not on this device.
    ///
    /// # Errors
    ///
    /// Returns [`GitPushTargetError::Unsupported`] when a configured hook has a name that an
    /// option cannot carry, and [`GitPushTargetError::Failed`] when Git fails.
    pub(super) async fn read(
        folder: GitFolder<'_>,
        push_url: &str,
    ) -> Result<Option<Self>, GitPushTargetError> {
        if !is_local_push_url(push_url) {
            return Ok(None);
        }
        let path = local_path(push_url).map_err(ChatError::from)?;
        let root = folder.root.to_path_buf();
        let names = tokio::task::spawn_blocking(move || {
            let path = expand_home_path_blocking(&root, path)?;
            // Git starts the command at the top level of the working tree.
            let base = working_tree_top_level_blocking(&root)?.unwrap_or(root);
            repository_hook_names_blocking(&base, &git_directories(&base, &path))
        })
        .await
        .map_err(|_| {
            ChatError::new(
                ChatErrorCode::DriverUnavailable,
                "Git is unavailable for this workspace",
                true,
            )
        })?
        .map_err(ChatError::from)?;
        Self::silencing(&names)
            .map(Some)
            .ok_or(GitPushTargetError::Unsupported)
    }

    /// Options that turn off the hooks named `names`, the hooks directory, and the programs a
    /// remote repository can choose. Returns `None` when a name holds `=`, where Git ends the
    /// key of a `-c` option.
    pub(super) fn silencing(names: &BTreeSet<String>) -> Option<Self> {
        if names.iter().any(|name| name.contains('=')) {
            return None;
        }
        let mut options = format!(
            "-c core.hooksPath={} -c core.fsmonitor= -c core.alternateRefsCommand=",
            shell_quote(empty_hooks_directory().as_os_str()).to_string_lossy()
        );
        for (key, value) in AUTOMATIC_MAINTENANCE_OFF {
            options.push_str(&format!(" -c {key}={value}"));
        }
        for name in names {
            let option = format!("hook.{name}.enabled=false");
            options.push_str(" -c ");
            options.push_str(&shell_quote(OsStr::new(&option)).to_string_lossy());
        }
        Some(Self { options })
    }

    /// The `--receive-pack` option of a push, which also refuses to update a checked out branch.
    pub(super) fn receive_pack(&self) -> String {
        format!(
            "--receive-pack=git {} -c receive.autogc=false -c receive.denyCurrentBranch=refuse receive-pack",
            self.options
        )
    }

    /// The `--upload-pack` option of a command that reads the remote's refs.
    pub(super) fn upload_pack(&self) -> String {
        format!("--upload-pack=git {} upload-pack", self.options)
    }
}

/// The path a local `url` names. Git decodes `%XX` escapes in a `file://` URL only.
pub(super) fn local_path(url: &str) -> Result<PathBuf, super::super::hardened::GitRunError> {
    let (scheme, Some(separator)) = url_scheme(url) else {
        return Ok(PathBuf::from(url));
    };
    let decoded = percent_decoded(&url[scheme.len() + separator.len()..]);
    let path = path_from_bytes(&decoded)?;
    let text = path.to_string_lossy();
    if has_drive_prefix(text.trim_start_matches('/')) {
        return Ok(PathBuf::from(text.trim_start_matches('/')));
    }
    if text.starts_with('/') {
        return Ok(path);
    }
    // A host part stays in the path, after two slashes.
    let mut with_host = OsString::from("//");
    with_host.push(path);
    Ok(PathBuf::from(with_host))
}

/// Decodes `%XX` escapes and keeps malformed ones as they are, as Git does.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escape = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
            .filter(|byte| *byte != 0);
        match escape {
            Some(byte) => {
                decoded.push(byte);
                index += 3;
            }
            None => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }
    decoded
}

/// Existing Git directories that `path`, read from `base`, can name.
pub(super) fn git_directories(base: &Path, path: &Path) -> Vec<OsString> {
    let location = base.join(path);
    REPOSITORY_SUFFIXES
        .iter()
        .map(|suffix| {
            let mut candidate = location.clone().into_os_string();
            candidate.push(suffix);
            candidate
        })
        .filter(|candidate| Path::new(candidate).exists())
        .collect()
}
