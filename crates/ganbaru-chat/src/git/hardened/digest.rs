//! Content digests that a device-local folder trust decision covers.
//!
//! The Git digest covers what can make Git run a program: command-bearing
//! keys from local or worktree configuration (including files those include),
//! the files of the repository hooks directory, and a work tree kept outside
//! the directory that holds `.git`, for the folder and each populated
//! submodule. Ordinary keys such as remotes, branches, and identity are left
//! out, so pushing a new branch or adding a remote never asks again.
//! `.gitattributes` is left out as well: it only selects drivers that
//! configuration defines, and a branch checkout that touches it must not ask
//! again.
//!
//! The provider digest covers project provider configuration that can run
//! commands: Claude project settings, project MCP servers, and the skills,
//! agents, and commands whose definitions can carry hooks or shell steps,
//! Codex project configuration, and the OpenCode and Grok project files and
//! folders, `.cursor` included because Grok reads it. Providers also search
//! the parents of the launch folder up to the repository root, so each parent
//! counts too, except the home directory and anything above it. Instructions
//! such as `CLAUDE.md` are left out, and so are the instruction-only skills and
//! commands OpenCode and Grok read from `.agents`, whose documented formats
//! carry no hooks and run no shell steps. Entries are digested per file so a
//! worktree can be checked against the folder decision. Each covered path has
//! its own bounds, and one past them is digested as exceeded, so it blocks
//! only the providers that load it.

use super::submodules::{Submodule, populated_submodules};
use super::{
    CommandKey, GIT_CONFIG_READ_DEADLINE, GitConfigEntry, GitConfigScope, GitFolderTrust,
    GitPolicy, GitRunError, GitStdout, StdoutSink, base_command, classify_key,
    empty_hooks_directory, execute, hardening_for, read_effective_config,
};
use ganbaru_chat_contracts::models::ProviderConfigurationPath;
use ganbaru_chat_providers::{nearest_repository_directory, repository_parents};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Most files a digest reads from one hooks directory tree.
pub const MAX_TRUST_DIGEST_HOOK_FILES: usize = 1_024;
/// Largest single file a digest reads.
pub const MAX_TRUST_DIGEST_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Most files a digest reads from one project provider directory, kept far
/// above realistic skill and agent collections.
pub const MAX_TRUST_DIGEST_PROVIDER_FILES: usize = 8_192;
/// Deepest subdirectory a digest walks.
const MAX_DIGEST_DIRECTORY_DEPTH: usize = 8;
/// Upper bound on the repository location output.
const MAX_LOCATION_OUTPUT_BYTES: usize = 64 * 1024;
const GIT_DIGEST_DOMAIN: &[u8] = b"ganbaru-folder-trust-git-v1";
const PROVIDER_DIGEST_DOMAIN: &[u8] = b"ganbaru-folder-trust-provider-v1";
const REQUESTED_DIGEST_DOMAIN: &[u8] = b"ganbaru-requested-git-configuration-v1";

/// SHA-256 digest of folder configuration covered by a trust decision.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FolderConfigDigest([u8; 32]);

impl FolderConfigDigest {
    /// Lowercase hexadecimal form used in device state.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Parses the form written by [`Self::to_hex`].
    pub fn from_hex(value: &str) -> Option<Self> {
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let mut bytes = [0_u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }

    #[cfg(test)]
    pub(crate) const fn zero() -> Self {
        Self([0; 32])
    }
}

/// Digests of one folder's configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderConfiguration {
    /// Repository programs, hooks, and a work tree kept elsewhere; verified
    /// before every trusted Git run.
    pub git: FolderConfigDigest,
    /// Project provider configuration that can run commands.
    pub provider: FolderConfigDigest,
    /// True when the folder defines no repository programs or hooks and keeps
    /// its files in place, so Git has nothing to decide.
    pub git_is_empty: bool,
    /// True when the folder has no project provider configuration.
    pub provider_is_empty: bool,
}

/// Reads and digests the configuration of the folder at `root`.
pub fn folder_configuration_blocking(root: &Path) -> Result<FolderConfiguration, GitRunError> {
    let policy = GitPolicy::internal(GitFolderTrust::Untrusted);
    let entries = read_effective_config(root, policy, &[], GIT_CONFIG_READ_DEADLINE, None)?;
    let submodules =
        populated_submodules(root, policy, &entries, &[], GIT_CONFIG_READ_DEADLINE, None)?;
    let git = git_configuration(root, &entries, &submodules, GIT_CONFIG_READ_DEADLINE, None)?;
    let provider = provider_configuration(root)?;
    Ok(FolderConfiguration {
        git: git.digest,
        provider: provider.digest,
        git_is_empty: git.is_empty,
        provider_is_empty: provider.is_empty,
    })
}

/// Async form of [`folder_configuration_blocking`].
pub async fn folder_configuration(root: PathBuf) -> Result<FolderConfiguration, GitRunError> {
    tokio::task::spawn_blocking(move || folder_configuration_blocking(&root))
        .await
        .map_err(|_| GitRunError::Unavailable)?
}

/// The configuration a requested run reads, as an agent's request records
/// it and its confirmation compares it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestedConfiguration {
    /// Every effective configuration entry in every scope, so remotes, URL
    /// rewrites, push settings, identity, and signing are all covered.
    pub digest: FolderConfigDigest,
    /// True when repository configuration (including files it includes)
    /// chooses how Git connects or authenticates: a credential helper, an SSH
    /// or proxy command, a proxy, a cookie file, or TLS trust. Such a folder is
    /// refused, because an agent could have written it.
    pub repository_connection: bool,
}

/// Reads the configuration a requested run in `root` would read.
pub fn requested_configuration_blocking(
    root: &Path,
) -> Result<RequestedConfiguration, GitRunError> {
    let entries = read_effective_config(
        root,
        GitPolicy::requested(),
        &[],
        GIT_CONFIG_READ_DEADLINE,
        None,
    )?;
    Ok(requested_configuration_of(&entries))
}

/// Async form of [`requested_configuration_blocking`].
pub async fn requested_configuration(root: PathBuf) -> Result<RequestedConfiguration, GitRunError> {
    tokio::task::spawn_blocking(move || requested_configuration_blocking(&root))
        .await
        .map_err(|_| GitRunError::Unavailable)?
}

pub(super) fn requested_configuration_of(entries: &[GitConfigEntry]) -> RequestedConfiguration {
    let mut hasher = DigestWriter::new(REQUESTED_DIGEST_DOMAIN);
    for entry in entries {
        hasher.field(scope_label(entry.scope).as_bytes());
        hasher.field(entry.key.as_bytes());
        match &entry.value {
            Some(value) => {
                hasher.field(b"=");
                hasher.field(value.as_bytes());
            }
            None => hasher.field(b"true"),
        }
    }
    RequestedConfiguration {
        digest: hasher.finish(),
        repository_connection: entries.iter().any(|entry| {
            entry.scope.is_repository()
                && classify_key(&entry.key).is_some_and(CommandKey::chooses_connection)
        }),
    }
}

pub(super) struct DigestOutcome {
    pub digest: FolderConfigDigest,
    pub is_empty: bool,
}

/// Digests the repository programs and hooks of `root` and of its populated
/// submodules from listings taken with the environment of the coming run.
pub(super) fn git_configuration(
    root: &Path,
    entries: &[GitConfigEntry],
    submodules: &[Submodule],
    deadline: Duration,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<DigestOutcome, GitRunError> {
    let mut hasher = DigestWriter::new(GIT_DIGEST_DOMAIN);
    let mut is_empty = hash_repository(&mut hasher, root, entries, deadline, cancel)?;
    for submodule in submodules {
        hasher.field(b"submodule");
        hasher.field(&submodule.relative);
        is_empty &= hash_repository(
            &mut hasher,
            &submodule.root,
            &submodule.entries,
            deadline,
            cancel,
        )?;
    }
    Ok(DigestOutcome {
        digest: hasher.finish(),
        is_empty,
    })
}

/// Adds the programs, the hooks, and a work tree kept elsewhere of one
/// repository to `hasher`. Returns true when it defines none.
fn hash_repository(
    hasher: &mut DigestWriter,
    root: &Path,
    entries: &[GitConfigEntry],
    deadline: Duration,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<bool, GitRunError> {
    let mut is_empty = true;
    for entry in entries
        .iter()
        .filter(|entry| entry.scope.is_repository() && classify_key(&entry.key).is_some())
    {
        is_empty = false;
        hasher.field(b"config");
        hasher.field(scope_label(entry.scope).as_bytes());
        hasher.field(entry.key.as_bytes());
        match &entry.value {
            Some(value) => hasher.field(value.as_bytes()),
            None => hasher.field(b"\0valueless"),
        }
    }
    let locations = repository_locations(root, deadline, cancel)?;
    if let Some(work_tree) = work_tree_outside(root, entries, locations.as_ref()) {
        is_empty = false;
        hasher.field(b"worktree");
        hasher.field(work_tree.as_os_str().as_encoded_bytes());
    }
    if let Some(hooks) = hooks_directory(root, entries, locations.as_ref()) {
        hasher.field(b"hooks");
        let files = hash_directory(hasher, &hooks)?;
        is_empty &= files == 0;
    }
    Ok(is_empty)
}

fn provider_configuration(root: &Path) -> Result<DigestOutcome, GitRunError> {
    let entries = provider_configuration_entries_blocking(root)?;
    Ok(DigestOutcome {
        digest: entries.digest(),
        is_empty: entries.is_empty(),
    })
}

/// Content digests of a folder's project provider configuration, keyed by
/// path relative to the folder root. Entries of a parent folder start with one
/// `../` per level. A covered path whose tree passes the digest bounds is
/// recorded as exceeded instead of read, so it blocks only the providers that
/// load it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProviderConfigurationEntries {
    files: BTreeMap<String, [u8; 32]>,
    exceeded: BTreeMap<String, ProviderConfigurationPath>,
}

impl ProviderConfigurationEntries {
    /// True when the folder has no project provider configuration.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.exceeded.is_empty()
    }

    /// Relative paths of the entries in sorted order, then of exceeded paths.
    /// The folder controls the entry names, so they are untrusted text.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .chain(self.exceeded.keys())
            .map(String::as_str)
    }

    /// Relative paths of the entries of `reads` whose content exceeded the
    /// digest bounds, so the digest cannot vouch for them and a provider
    /// loading them cannot start.
    pub fn exceeded_paths<'a>(
        &'a self,
        reads: &'a [ProviderConfigurationPath],
    ) -> impl Iterator<Item = &'a str> {
        self.exceeded
            .iter()
            .filter(|(_, path)| reads.contains(path))
            .map(|(relative, _)| relative.as_str())
    }

    /// True when every entry here exists in `other` with the same content, so
    /// a decision about `other` already covers it.
    pub fn is_covered_by(&self, other: &Self) -> bool {
        self.uncovered_paths(other).next().is_none()
    }

    /// Relative paths of the entries `other` lacks or holds with different
    /// content in sorted order, then of paths exceeded here but not in
    /// `other`. An exceeded path never vouches for content, and a provider
    /// loading it cannot start, so exceeding in both counts as covered. The
    /// folder controls the entry names, so they are untrusted text.
    pub fn uncovered_paths<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = &'a str> {
        self.files
            .iter()
            .filter(|(path, digest)| other.files.get(*path) != Some(*digest))
            .map(|(path, _)| path.as_str())
            .chain(
                self.exceeded
                    .keys()
                    .filter(|path| !other.exceeded.contains_key(*path))
                    .map(String::as_str),
            )
    }

    /// The digest a folder trust record stores for these entries.
    pub fn digest(&self) -> FolderConfigDigest {
        let mut hasher = DigestWriter::new(PROVIDER_DIGEST_DOMAIN);
        for (path, digest) in &self.files {
            hasher.field(path.as_bytes());
            hasher.field(digest);
        }
        for path in self.exceeded.keys() {
            hasher.field(b"exceeded");
            hasher.field(path.as_bytes());
        }
        hasher.finish()
    }

    fn insert(&mut self, path: String, bytes: &[u8]) {
        self.files.insert(path, Sha256::digest(bytes).into());
    }

    #[cfg(test)]
    pub(crate) fn from_files(files: &[(&str, &str)]) -> Self {
        let mut entries = Self::default();
        for (path, contents) in files {
            entries.insert((*path).to_string(), contents.as_bytes());
        }
        entries
    }
}

/// Reads the project provider configuration that applies to the folder at
/// `root`: its own, and that of its parents up to the top of the repository.
pub fn provider_configuration_entries_blocking(
    root: &Path,
) -> Result<ProviderConfigurationEntries, GitRunError> {
    provider_configuration_entries_below(root, home_directory().as_deref())
}

/// Reads the entries of [`provider_configuration_entries_blocking`] with `home`
/// as the user's home directory, whose own configuration never counts.
pub(crate) fn provider_configuration_entries_below(
    root: &Path,
    home: Option<&Path>,
) -> Result<ProviderConfigurationEntries, GitRunError> {
    let mut entries = ProviderConfigurationEntries::default();
    read_provider_directory(root, "", &mut entries)?;
    let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut prefix = String::new();
    for parent in repository_parents(&canonical, home) {
        prefix.push_str("../");
        read_provider_directory(parent, &prefix, &mut entries)?;
    }
    Ok(entries)
}

/// Adds the covered paths of one directory, each name after `prefix`.
fn read_provider_directory(
    directory: &Path,
    prefix: &str,
    entries: &mut ProviderConfigurationEntries,
) -> Result<(), GitRunError> {
    for &path in ProviderConfigurationPath::ALL {
        let mut found = ProviderConfigurationEntries::default();
        match read_provider_path(directory, path, &mut found) {
            Ok(()) => entries.files.extend(
                found
                    .files
                    .into_iter()
                    .map(|(name, digest)| (format!("{prefix}{name}"), digest)),
            ),
            Err(WalkError::Exceeded(_)) => {
                entries
                    .exceeded
                    .insert(format!("{prefix}{}", path.relative_path()), path);
            }
            Err(WalkError::Failed(error)) => return Err(error),
        }
    }
    Ok(())
}

/// Reads one covered path, a single file or a whole tree with its own bounds,
/// so one oversized tree never consumes the bounds of another provider's.
fn read_provider_path(
    root: &Path,
    path: ProviderConfigurationPath,
    found: &mut ProviderConfigurationEntries,
) -> Result<(), WalkError> {
    let relative = path.relative_path();
    if !path.is_directory() {
        if let Some(bytes) = read_bounded(&root.join(relative)).map_err(WalkError::from_read)? {
            found.insert(relative.to_string(), &bytes);
        }
        return Ok(());
    }
    let walk = DirectoryWalk {
        limit: MAX_TRUST_DIGEST_PROVIDER_FILES,
        skip_samples: false,
    };
    let mut files = 0;
    walk.visit(
        &root.join(relative),
        Path::new(relative),
        0,
        &mut files,
        &mut |path, bytes| found.insert(portable_path(path), bytes),
    )
}

/// Async form of [`provider_configuration_entries_blocking`].
pub async fn provider_configuration_entries(
    root: PathBuf,
) -> Result<ProviderConfigurationEntries, GitRunError> {
    tokio::task::spawn_blocking(move || provider_configuration_entries_blocking(&root))
        .await
        .map_err(|_| GitRunError::Unavailable)?
}

/// Relative path with `/` separators, so digests match across platforms.
fn portable_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) struct RepositoryLocations {
    pub common_directory: PathBuf,
    pub top_level: PathBuf,
}

/// Locates the common Git directory and the top level of the working tree.
/// Returns `None` outside a repository.
pub(super) fn repository_locations(
    root: &Path,
    deadline: Duration,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<Option<RepositoryLocations>, GitRunError> {
    let policy = GitPolicy::internal(GitFolderTrust::Untrusted);
    let mut command = base_command(root);
    hardening_for(
        policy,
        &[],
        &super::GitInheritedEnvironment::current(policy),
        empty_hooks_directory(),
    )
    .apply(&mut command);
    command.args(["rev-parse", "--git-common-dir", "--show-toplevel"]);
    let output = execute(
        command,
        None,
        StdoutSink::Target(GitStdout::Memory(MAX_LOCATION_OUTPUT_BYTES)),
        deadline.min(GIT_CONFIG_READ_DEADLINE),
        cancel,
    )?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8(output.stdout).map_err(|_| GitRunError::Configuration)?;
    let mut lines = text.lines();
    let (Some(common), Some(top_level), None) = (lines.next(), lines.next(), lines.next()) else {
        return Err(GitRunError::Configuration);
    };
    let common = Path::new(common);
    Ok(Some(RepositoryLocations {
        common_directory: if common.is_absolute() {
            common.to_path_buf()
        } else {
            root.join(common)
        },
        top_level: PathBuf::from(top_level),
    }))
}

/// The work tree that repository configuration names, as written. Submodules
/// always name one, which points back at their own directory.
pub(super) fn configured_work_tree(entries: &[GitConfigEntry]) -> Option<&str> {
    entries
        .iter()
        .rev()
        .find(|entry| {
            entry.scope.is_repository() && entry.key.eq_ignore_ascii_case("core.worktree")
        })
        .map(|entry| entry.value.as_deref().unwrap_or_default())
}

/// The work tree of the repository at `root` when its configuration keeps the
/// files outside the directory that holds the `.git` entry. A configured work
/// tree that Git cannot use counts as outside, with the path as written.
pub(super) fn work_tree_outside(
    root: &Path,
    entries: &[GitConfigEntry],
    locations: Option<&RepositoryLocations>,
) -> Option<PathBuf> {
    let configured = configured_work_tree(entries)?;
    let Some(locations) = locations else {
        return Some(PathBuf::from(configured));
    };
    let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let work_tree = canonical(&locations.top_level);
    let in_place = nearest_repository_directory(&canonical(root)) == Some(work_tree.as_path());
    (!in_place).then_some(work_tree)
}

/// Resolves the hooks directory repository content controls. Hooks chosen by
/// the user's own configuration are not part of the digest.
fn hooks_directory(
    root: &Path,
    entries: &[GitConfigEntry],
    locations: Option<&RepositoryLocations>,
) -> Option<PathBuf> {
    let configured = entries
        .iter()
        .rev()
        .find(|entry| entry.key.eq_ignore_ascii_case("core.hookspath"));
    match configured {
        Some(entry) if !entry.scope.is_repository() => None,
        Some(entry) => {
            let value = entry.value.as_deref().unwrap_or_default();
            let base = locations.map_or(root, |locations| locations.top_level.as_path());
            Some(resolve_configured_path(base, value))
        }
        None => locations.map(|locations| locations.common_directory.join("hooks")),
    }
}

fn resolve_configured_path(base: &Path, value: &str) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/")
        && let Some(home) = home_directory()
    {
        return home.join(rest);
    }
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn home_directory() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Hashes the regular files below `directory` in name order, skipping Git's
/// `*.sample` templates. Returns how many files were hashed.
fn hash_directory(hasher: &mut DigestWriter, directory: &Path) -> Result<usize, GitRunError> {
    let mut files = 0;
    let walk = DirectoryWalk {
        limit: MAX_TRUST_DIGEST_HOOK_FILES,
        skip_samples: true,
    };
    walk.visit(
        directory,
        Path::new(""),
        0,
        &mut files,
        &mut |path, bytes| {
            hasher.field(path.to_string_lossy().as_bytes());
            hasher.field(bytes);
        },
    )
    .map_err(WalkError::into_inner)?;
    if files == 0 {
        hasher.field(b"\0empty");
    }
    Ok(files)
}

/// Why a bounded walk stopped.
enum WalkError {
    /// The tree passed a file count, entry, depth, or file size bound.
    Exceeded(GitRunError),
    /// The tree could not be read.
    Failed(GitRunError),
}

impl WalkError {
    fn from_read(error: GitRunError) -> Self {
        match error {
            GitRunError::OutputTooLarge => Self::Exceeded(error),
            error => Self::Failed(error),
        }
    }

    fn into_inner(self) -> GitRunError {
        match self {
            Self::Exceeded(error) | Self::Failed(error) => error,
        }
    }
}

/// Bounded walk over the regular files of one directory tree in name order.
struct DirectoryWalk {
    /// Most files, and most entries in one directory, before the walk fails.
    limit: usize,
    /// Skips Git's `*.sample` templates at the top level.
    skip_samples: bool,
}

impl DirectoryWalk {
    fn visit(
        &self,
        directory: &Path,
        relative: &Path,
        depth: usize,
        files: &mut usize,
        visit: &mut dyn FnMut(&Path, &[u8]),
    ) -> Result<(), WalkError> {
        let exceeded = || WalkError::Exceeded(GitRunError::Configuration);
        let reader = match fs::read_dir(directory) {
            Ok(reader) => reader,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotADirectory => return Ok(()),
            Err(_) => return Err(WalkError::Failed(GitRunError::Configuration)),
        };
        let mut names = Vec::new();
        for entry in reader {
            let entry = entry.map_err(|_| WalkError::Failed(GitRunError::Configuration))?;
            names.push(entry.file_name());
            if names.len() > self.limit {
                return Err(exceeded());
            }
        }
        names.sort();
        for name in names {
            let path = directory.join(&name);
            let relative = relative.join(&name);
            let Ok(metadata) = fs::metadata(&path) else {
                continue;
            };
            if metadata.is_dir() {
                if depth + 1 >= MAX_DIGEST_DIRECTORY_DEPTH {
                    return Err(exceeded());
                }
                self.visit(&path, &relative, depth + 1, files, visit)?;
                continue;
            }
            let sample = self.skip_samples
                && depth == 0
                && Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext == "sample");
            if !metadata.is_file() || sample {
                continue;
            }
            *files += 1;
            if *files > self.limit {
                return Err(exceeded());
            }
            if let Some(bytes) = read_bounded(&path).map_err(WalkError::from_read)? {
                visit(&relative, &bytes);
            }
        }
        Ok(())
    }
}

/// Reads a whole file of at most [`MAX_TRUST_DIGEST_FILE_BYTES`]. Missing
/// files and directories read as `None`.
fn read_bounded(path: &Path) -> Result<Option<Vec<u8>>, GitRunError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(_) => return Err(GitRunError::Configuration),
    };
    let metadata = file.metadata().map_err(|_| GitRunError::Configuration)?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(MAX_TRUST_DIGEST_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| GitRunError::Configuration)?;
    if bytes.len() as u64 > MAX_TRUST_DIGEST_FILE_BYTES {
        return Err(GitRunError::OutputTooLarge);
    }
    Ok(Some(bytes))
}

fn scope_label(scope: GitConfigScope) -> &'static str {
    match scope {
        GitConfigScope::System => "system",
        GitConfigScope::Global => "global",
        GitConfigScope::Local => "local",
        GitConfigScope::Worktree => "worktree",
        GitConfigScope::Command => "command",
        GitConfigScope::Unknown => "unknown",
    }
}

/// Length-prefixed SHA-256 writer, so adjacent fields cannot run together.
struct DigestWriter(Sha256);

impl DigestWriter {
    fn new(domain: &[u8]) -> Self {
        let mut writer = Self(Sha256::new());
        writer.field(domain);
        writer
    }

    fn field(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    fn finish(self) -> FolderConfigDigest {
        FolderConfigDigest(self.0.finalize().into())
    }
}
