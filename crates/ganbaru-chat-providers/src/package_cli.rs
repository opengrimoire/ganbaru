//! The executable of a CLI that its vendor publishes as an npm package.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[cfg(windows)]
const MAX_SHIM_BYTES: u64 = 64 * 1024;

/// A CLI and where its npm package keeps the program that a Windows shim starts.
pub(crate) struct PackageCli {
    pub(crate) provider_name: &'static str,
    /// Paths from the folder of the shim, in order of preference. A `.js` entry runs with Node.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "only Windows runs the entry file itself")
    )]
    pub(crate) entries: &'static [&'static str],
}

/// What to start, and the arguments that come before those of the launch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageExecutable {
    pub executable: PathBuf,
    pub prefix_arguments: Vec<String>,
}

impl PackageCli {
    /// Resolves the configured name or path to a file that can start.
    ///
    /// A Windows command shim passes its arguments through a shell, so it is replaced with the
    /// package entry it stands for, and refused when there is none.
    pub(crate) fn resolve(
        &self,
        configured: &str,
        environment: &BTreeMap<String, String>,
    ) -> ChatResult<PackageExecutable> {
        let configured = configured.trim();
        if configured.is_empty() || configured.contains('\0') {
            return Err(ChatError::validation(
                "executable",
                format!("{} executable is required", self.provider_name),
            ));
        }
        let candidate = if path_has_separator(configured) {
            absolute_path(configured, "executable")?
        } else {
            find_on_path(configured, environment).ok_or_else(|| self.missing_error())?
        };
        let candidate = fs::canonicalize(candidate).map_err(|_| self.missing_error())?;
        if !candidate.is_file() || !is_executable(&candidate) {
            return Err(self.missing_error());
        }
        self.resolve_windows_shim(candidate, environment)
    }

    #[cfg(windows)]
    fn resolve_windows_shim(
        &self,
        candidate: PathBuf,
        environment: &BTreeMap<String, String>,
    ) -> ChatResult<PackageExecutable> {
        let extension = candidate
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension != "cmd" && extension != "bat" && extension != "ps1" {
            return Ok(PackageExecutable {
                executable: candidate,
                prefix_arguments: Vec::new(),
            });
        }
        let size = candidate
            .metadata()
            .map_err(|_| self.missing_error())?
            .len();
        if size > MAX_SHIM_BYTES {
            return Err(ChatError::new(
                ChatErrorCode::ConfigurationInvalid,
                format!(
                    "{} Windows command shim is too large to inspect safely",
                    self.provider_name
                ),
                true,
            ));
        }
        let parent = candidate.parent().ok_or_else(|| self.missing_error())?;
        let Some(entry) = self
            .entries
            .iter()
            .map(|entry| parent.join(entry))
            .find(|entry| entry.is_file())
        else {
            return Err(ChatError::new(
                ChatErrorCode::ConfigurationInvalid,
                format!(
                    "{} Windows shim does not resolve to an official package entry",
                    self.provider_name
                ),
                true,
            ));
        };
        let entry = fs::canonicalize(entry).map_err(|_| self.missing_error())?;
        if entry.extension().and_then(OsStr::to_str) == Some("exe") {
            return Ok(PackageExecutable {
                executable: entry,
                prefix_arguments: Vec::new(),
            });
        }
        let sibling_node = parent.join("node.exe");
        let node = if sibling_node.is_file() {
            sibling_node
        } else {
            find_on_path("node", environment).ok_or_else(|| self.missing_error())?
        };
        Ok(PackageExecutable {
            executable: fs::canonicalize(node).map_err(|_| self.missing_error())?,
            prefix_arguments: vec![entry.to_string_lossy().into_owned()],
        })
    }

    #[cfg(not(windows))]
    fn resolve_windows_shim(
        &self,
        candidate: PathBuf,
        _environment: &BTreeMap<String, String>,
    ) -> ChatResult<PackageExecutable> {
        Ok(PackageExecutable {
            executable: candidate,
            prefix_arguments: Vec::new(),
        })
    }

    fn missing_error(&self) -> ChatError {
        ChatError::new(
            ChatErrorCode::ExecutableMissing,
            format!("{} executable could not be resolved", self.provider_name),
            true,
        )
    }
}

/// Reads `value` as an absolute path, with `~` as the home of the user. `field` names it in the
/// error.
pub(crate) fn absolute_path(value: &str, field: &str) -> ChatResult<PathBuf> {
    let expanded = expand_user_path(value)?;
    if !expanded.is_absolute()
        || expanded
            .components()
            .any(|part| part == Component::ParentDir)
    {
        return Err(ChatError::validation(field, "path must be absolute"));
    }
    Ok(expanded)
}

fn expand_user_path(value: &str) -> ChatResult<PathBuf> {
    if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        let home = user_home().ok_or_else(|| {
            ChatError::validation("path", "user home directory could not be resolved")
        })?;
        return Ok(if value.len() == 1 {
            home
        } else {
            home.join(&value[2..])
        });
    }
    if value.starts_with('~') {
        return Err(ChatError::validation(
            "path",
            "named-user home expansion is unsupported",
        ));
    }
    Ok(PathBuf::from(value))
}

pub(crate) fn user_home() -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["USERPROFILE", "HOME"];
    #[cfg(not(windows))]
    let names = ["HOME", "USERPROFILE"];
    names
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
}

/// The bytes that stand for `path` in an identity digest.
pub(crate) fn path_identity_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().to_lowercase().into_bytes()
    }
}

fn path_has_separator(value: &str) -> bool {
    value.contains('/') || value.contains('\\') || Path::new(value).is_absolute()
}

fn find_on_path(name: &str, environment: &BTreeMap<String, String>) -> Option<PathBuf> {
    let path = environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))?
        .1
        .clone();
    for directory in crate::executable_search::path_search_directories(OsStr::new(&path)) {
        for extension in executable_extensions(name, environment) {
            let candidate = directory.join(format!("{name}{extension}"));
            if crate::executable_search::is_safe_executable_candidate(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(windows)]
fn executable_extensions(name: &str, environment: &BTreeMap<String, String>) -> Vec<String> {
    if Path::new(name).extension().is_some() {
        return vec![String::new()];
    }
    environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("PATHEXT"))
        .map(|(_, value)| value.split(';').map(str::to_ascii_lowercase).collect())
        .unwrap_or_else(|| vec![".exe".to_string(), ".cmd".to_string(), ".bat".to_string()])
}

#[cfg(not(windows))]
fn executable_extensions(_name: &str, _environment: &BTreeMap<String, String>) -> Vec<String> {
    vec![String::new()]
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}
