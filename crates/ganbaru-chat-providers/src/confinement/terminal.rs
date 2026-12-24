//! The policy and environment of the commands a confined agent runs.

use super::toolchains::{ToolchainGrants, resolve_existing, toolchain_grants};
use super::{DEVICE_WRITE, existing_paths, sandbox_policy_error};
use crate::models::*;
use ganbaru_sandbox::{NetworkAccess, SandboxPolicy};
use std::path::{Path, PathBuf};

/// System trees a confined terminal command reads.
const TERMINAL_SYSTEM_READ: &[&str] =
    &["/etc", "/proc", "/dev/urandom", "/dev/random", "/dev/zero"];
/// System trees a confined terminal command executes from, the dynamic loader among them.
const TERMINAL_SYSTEM_EXECUTE: &[&str] = &[
    "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32", "/opt",
];
/// App environment variables a confined terminal command keeps, apart from `PATH`.
const TERMINAL_KEPT_ENVIRONMENT: &[&str] = &["LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE", "TERM"];
/// `PATH` of a confined terminal command when the app has none.
const TERMINAL_DEFAULT_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
/// The `env` program that applies requested variables inside the sandbox.
pub(super) const CONFINED_ENV: &str = "/usr/bin/env";

/// The `env` arguments that set `environment` and then run `program` with `arguments`.
pub(crate) fn confined_env_arguments<'a>(
    program: &str,
    arguments: &[String],
    environment: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> ChatResult<Vec<String>> {
    if program.contains('=') {
        return Err(ChatError::validation(
            "command",
            "ACP terminal program names cannot contain =",
        ));
    }
    let mut confined = vec!["--".to_string()];
    for (name, value) in environment {
        // `env` splits each assignment at its first `=`, so a name holding one would set
        // another variable.
        if name.is_empty() || name.contains('=') {
            return Err(ChatError::validation(
                "env",
                "ACP terminal variable names cannot be empty or contain =",
            ));
        }
        confined.push(format!("{name}={value}"));
    }
    confined.push(program.to_string());
    confined.extend(arguments.iter().cloned());
    Ok(confined)
}

/// The toolchain folders on `PATH` a confined command may execute from.
///
/// Relative entries, folders that do not resolve, and folders that contain the home directory or
/// the working folder are left out, so a broad entry such as `/` or the home directory never
/// opens the user's files. An entry that lies in the working folder or passes through it gets no
/// grant of its own: the grant of the working folder already covers the programs inside it.
pub(crate) fn toolchain_directories(
    entries: impl IntoIterator<Item = PathBuf>,
    home: Option<&Path>,
    workspace: &Path,
    resolve: impl Fn(&Path) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    for entry in entries {
        if !entry.is_absolute() {
            continue;
        }
        let Some(directory) = resolve(&entry) else {
            continue;
        };
        let opens_user_files = home.is_some_and(|home| home.starts_with(&directory))
            || workspace.starts_with(&directory);
        let passes_through_workspace = entry.starts_with(workspace)
            || entry.ancestors().any(|ancestor| {
                resolve(ancestor).is_some_and(|resolved| resolved.starts_with(workspace))
            });
        if !opens_user_files && !passes_through_workspace && !directories.contains(&directory) {
            directories.push(directory);
        }
    }
    directories
}

/// The policy of one confined terminal command.
pub(crate) fn terminal_policy(
    workspace: &Path,
    temporary: &Path,
    toolchains: &[PathBuf],
    homes: &ToolchainGrants,
    exists: impl Fn(&Path) -> bool,
    provider: &str,
) -> ChatResult<SandboxPolicy> {
    let mut execute = existing_paths(TERMINAL_SYSTEM_EXECUTE, &exists);
    execute.push(workspace.to_path_buf());
    for path in toolchains.iter().chain(&homes.execute) {
        if !execute.contains(path) {
            execute.push(path.clone());
        }
    }
    let mut write = vec![workspace.to_path_buf(), temporary.to_path_buf()];
    write.extend(existing_paths(DEVICE_WRITE, &exists));
    write.extend(homes.write.iter().cloned());
    if temporary.starts_with(workspace) || workspace.starts_with(temporary) {
        return Err(sandbox_policy_error(provider));
    }
    let mut read = existing_paths(TERMINAL_SYSTEM_READ, &exists);
    read.extend(homes.read.iter().cloned());
    Ok(SandboxPolicy {
        read,
        execute,
        write,
        network: NetworkAccess::Denied,
    })
}

/// The policy and environment of the commands one agent session runs in a working folder.
pub(crate) struct ConfinedCommands {
    pub policy: SandboxPolicy,
    /// The whole environment of a command, in place of the app environment.
    pub environment: Vec<(String, std::ffi::OsString)>,
}

impl ConfinedCommands {
    /// The terminal policy for `workspace`, with `temporary` as the private home and temporary
    /// directory, plus `read` for paths a provider's shell must also read.
    pub(crate) fn prepare(
        workspace: &Path,
        temporary: &Path,
        read: &[PathBuf],
        provider: &str,
    ) -> ChatResult<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .and_then(|home| std::fs::canonicalize(home).ok());
        let search_path = std::env::var_os("PATH");
        let toolchains = toolchain_directories(
            search_path
                .as_deref()
                .map(std::env::split_paths)
                .into_iter()
                .flatten(),
            home.as_deref(),
            workspace,
            |path| {
                std::fs::canonicalize(path)
                    .ok()
                    .filter(|path| path.is_dir())
            },
        );
        let homes = toolchain_grants(
            |name| std::env::var_os(name),
            home.as_deref(),
            workspace,
            resolve_existing,
        );
        let mut policy = terminal_policy(
            workspace,
            temporary,
            &toolchains,
            &homes,
            |path| path.exists(),
            provider,
        )?;
        policy.read.extend(read.iter().cloned());
        let mut environment = vec![
            (
                "PATH".to_string(),
                search_path.unwrap_or_else(|| TERMINAL_DEFAULT_PATH.into()),
            ),
            ("HOME".to_string(), temporary.as_os_str().to_owned()),
            ("TMPDIR".to_string(), temporary.as_os_str().to_owned()),
        ];
        environment.extend(
            TERMINAL_KEPT_ENVIRONMENT.iter().filter_map(|name| {
                std::env::var_os(name).map(|value| ((*name).to_string(), value))
            }),
        );
        environment.extend(homes.environment);
        Ok(Self {
            policy,
            environment,
        })
    }
}
