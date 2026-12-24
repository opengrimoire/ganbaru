//! Project-owned working folders and device-local binding authorization.

mod external_open;
pub mod files;
pub mod mutation;
pub use external_open::*;
pub use ganbaru_chat_contracts::protected_paths;
#[cfg(test)]
mod trust_tests;

use super::models::{
    ChatError, ChatErrorCode, ChatResult, ProjectWorkingFolderId, RepositoryKind, UtcTimestamp,
};
use crate::git::GitFolder;
use crate::git::hardened::{
    FolderConfigDigest, FolderConfiguration, GitFolderTrust, ProviderConfigurationEntries,
};
use chrono::{SecondsFormat, Utc};
use ganbaru_chat_contracts::models::ProjectConfigurationAccess;
use ganbaru_working_folders::{
    ProjectWorkingFolderBindingState, WorkingFolderDeviceScope, WorkingFolderTrustRecord,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};

const MAX_GIT_CONFIG_BYTES: u64 = 1_048_576;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingFolderBindingStatus {
    Unbound,
    Available,
    Missing,
    RepositoryMismatch,
}

/// Device-local trust decision for a folder's repository programs, hooks, and
/// provider configuration, as recorded without rereading the folder.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingFolderTrustState {
    /// No decision is recorded; user Git actions ask first.
    Undecided,
    Trusted,
    Untrusted,
}

impl WorkingFolderTrustState {
    /// Reads the recorded decision for `id` in `scope`.
    pub fn recorded(scope: &WorkingFolderDeviceScope, id: &ProjectWorkingFolderId) -> Self {
        match scope.trust.get(id) {
            None => Self::Undecided,
            Some(record) if record.trusted => Self::Trusted,
            Some(_) => Self::Untrusted,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkingFolderAuthorizationOperation {
    ProviderStart,
    FileRead,
    FileWrite,
    MentionResolution,
    TerminalStart,
    Git,
    /// A Git action the user started that may run the folder's hooks and
    /// repository programs, such as commit, push, or staging.
    GitUser,
    Diff,
    Restore,
}

impl WorkingFolderAuthorizationOperation {
    pub const ALL: [Self; 9] = [
        Self::ProviderStart,
        Self::FileRead,
        Self::FileWrite,
        Self::MentionResolution,
        Self::TerminalStart,
        Self::Git,
        Self::GitUser,
        Self::Diff,
        Self::Restore,
    ];

    fn requires_repository_continuity(self) -> bool {
        matches!(self, Self::Git | Self::GitUser | Self::Diff | Self::Restore)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorkingFolder {
    pub id: ProjectWorkingFolderId,
    pub project_id: String,
    pub display_name: String,
    pub kind: WorkingFolderKind,
    pub managed_relative_path: Option<String>,
    pub sort_order: u64,
    pub repository_kind: RepositoryKind,
    pub repository_identity: Option<String>,
    pub created_at: UtcTimestamp,
    pub updated_at: UtcTimestamp,
    pub archived_at: Option<UtcTimestamp>,
    pub revision: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectWorkingFolderRequest {
    pub id: ProjectWorkingFolderId,
    pub project_id: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingFolderKind {
    Managed,
    External,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorkingFolderRead {
    pub working_folder: ProjectWorkingFolder,
    pub binding_status: WorkingFolderBindingStatus,
    pub canonical_path: Option<String>,
    pub last_verified_at: Option<UtcTimestamp>,
    pub current_branch: Option<String>,
    pub trust: WorkingFolderTrustState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryProbe {
    pub kind: RepositoryKind,
    pub identity: Option<String>,
    pub compatibility_identity: Option<String>,
    pub current_branch: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthorizedWorkingFolder {
    pub working_folder_id: ProjectWorkingFolderId,
    pub canonical_path: PathBuf,
    pub repository_kind: RepositoryKind,
    /// Logical repository identity used by persisted Chat records.
    pub repository_identity: Option<String>,
    /// Filesystem identity of the currently authorized Git common directory.
    pub repository_storage_identity: Option<String>,
    /// Device-local trust decision for repository programs and hooks.
    pub git_trust: GitFolderTrust,
    /// Whether a provider started here may load project provider
    /// configuration. Restricted until a provider start settles it against the
    /// folder trust decision.
    pub project_configuration: ProjectConfigurationAccess,
}

impl AuthorizedWorkingFolder {
    /// Returns the folder as a Git run target with its trust decision.
    pub fn git_folder(&self) -> GitFolder<'_> {
        GitFolder::new(&self.canonical_path, self.git_trust)
    }
}

pub fn prepare_workspace_binding(
    workspace: &ProjectWorkingFolder,
    selected_path: &Path,
) -> ChatResult<(RepositoryProbe, ProjectWorkingFolderBindingState)> {
    let canonical_path = canonical_existing_directory(selected_path)?;
    let probe = probe_repository(&canonical_path)?;
    let binding = ProjectWorkingFolderBindingState {
        canonical_path: path_to_string(&canonical_path)?,
        filesystem_identity: filesystem_identity(&canonical_path, b"working-folder")?,
        repository_kind: probe.kind,
        repository_identity: match workspace.repository_kind {
            RepositoryKind::Git => workspace.repository_identity.clone(),
            RepositoryKind::None => probe.compatibility_identity.clone(),
        },
        repository_storage_identity: probe.identity.clone(),
        last_verified_at: now_timestamp()?,
    };
    Ok((probe, binding))
}

pub fn authorize_workspace(
    workspace: &ProjectWorkingFolder,
    scope: &WorkingFolderDeviceScope,
    operation: WorkingFolderAuthorizationOperation,
) -> ChatResult<AuthorizedWorkingFolder> {
    let binding = scope.bindings.get(&workspace.id).ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::ConfigurationInvalid,
            "This device has no binding for the project working folder",
            true,
        )
    })?;
    let canonical_path = canonical_existing_directory(Path::new(&binding.canonical_path))?;
    if path_to_string(&canonical_path)? != binding.canonical_path {
        return Err(ChatError::new(
            ChatErrorCode::ConfigurationInvalid,
            "The project working-folder binding is stale and must be located again",
            true,
        ));
    }
    let current_filesystem_identity = filesystem_identity(&canonical_path, b"working-folder")?;
    if binding.filesystem_identity != current_filesystem_identity {
        return Err(folder_identity_mismatch_error());
    }
    let probe = match probe_repository(&canonical_path) {
        Ok(probe) => Some(probe),
        Err(_) if !operation.requires_repository_continuity() => None,
        Err(error) => return Err(error),
    };
    let repository_matches = probe
        .as_ref()
        .is_some_and(|probe| repository_matches_binding(workspace, binding, probe));
    if operation.requires_repository_continuity() && !repository_matches {
        return Err(repository_mismatch_error());
    }
    let repository_kind = probe
        .as_ref()
        .filter(|_| repository_matches)
        .map_or(RepositoryKind::None, |probe| probe.kind);
    let repository_storage_identity = probe
        .filter(|_| repository_matches)
        .and_then(|probe| probe.identity);
    Ok(AuthorizedWorkingFolder {
        working_folder_id: workspace.id.clone(),
        canonical_path,
        repository_kind,
        repository_identity: repository_matches
            .then(|| workspace.repository_identity.clone())
            .flatten(),
        repository_storage_identity,
        git_trust: folder_git_trust(scope, &workspace.id),
        project_configuration: ProjectConfigurationAccess::Restricted,
    })
}

/// Resolves the recorded trust decision for a folder. A missing, declined, or
/// unreadable record is untrusted; a trusted record still applies only while
/// the folder's configuration matches its digest.
pub fn folder_git_trust(
    scope: &WorkingFolderDeviceScope,
    working_folder_id: &ProjectWorkingFolderId,
) -> GitFolderTrust {
    scope
        .trust
        .get(working_folder_id)
        .filter(|record| record.trusted)
        .and_then(|record| FolderConfigDigest::from_hex(&record.git_configuration_digest))
        .map_or(GitFolderTrust::Untrusted, GitFolderTrust::Trusted)
}

/// What a user Git action needs from the folder's trust record before it runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrustDecisionCheck {
    /// A recorded decision, trusted or declined, covers the current Git
    /// configuration. A declined decision runs the action untrusted.
    Decided,
    /// The folder defines no repository programs or hooks, so a trusted
    /// record for this configuration is written without asking.
    NothingToDecide,
    /// No decision covers the current Git configuration; the user decides.
    Required,
}

/// Compares the folder's recorded decision with its current configuration.
pub fn check_trust_decision(
    scope: &WorkingFolderDeviceScope,
    working_folder_id: &ProjectWorkingFolderId,
    configuration: &FolderConfiguration,
) -> TrustDecisionCheck {
    let current = configuration.git.to_hex();
    match scope.trust.get(working_folder_id) {
        Some(record) if record.git_configuration_digest == current => TrustDecisionCheck::Decided,
        _ if configuration.git_is_empty => TrustDecisionCheck::NothingToDecide,
        _ => TrustDecisionCheck::Required,
    }
}

/// What a provider start may load from project provider configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectConfigurationCheck {
    /// The recorded decision, or the absence of configuration, settles it.
    Decided(ProjectConfigurationAccess),
    /// No decision covers the folder's current provider configuration; the
    /// user decides before the provider starts.
    Required,
}

/// Decides whether a provider started in a folder may load its project
/// configuration. `root` is the bound folder the trust record describes and
/// `launch` is the directory the provider starts in, which is a worktree for
/// isolated environments. A worktree loads project configuration only when
/// every entry it has is one the folder decision already covers.
pub fn check_project_configuration(
    scope: &WorkingFolderDeviceScope,
    working_folder_id: &ProjectWorkingFolderId,
    root: &ProviderConfigurationEntries,
    launch: &ProviderConfigurationEntries,
) -> ProjectConfigurationCheck {
    let access = |trusted: bool| {
        if trusted && launch.is_covered_by(root) {
            ProjectConfigurationAccess::Trusted
        } else {
            ProjectConfigurationAccess::Restricted
        }
    };
    if root.is_empty() {
        return ProjectConfigurationCheck::Decided(access(true));
    }
    let current = root.digest().to_hex();
    match scope.trust.get(working_folder_id) {
        Some(record) if record.provider_configuration_digest == current => {
            ProjectConfigurationCheck::Decided(access(record.trusted))
        }
        _ => ProjectConfigurationCheck::Required,
    }
}

/// Builds the record of a decision about `configuration`.
pub fn trust_record(
    configuration: &FolderConfiguration,
    trusted: bool,
    decided_at: UtcTimestamp,
) -> WorkingFolderTrustRecord {
    WorkingFolderTrustRecord {
        git_configuration_digest: configuration.git.to_hex(),
        provider_configuration_digest: configuration.provider.to_hex(),
        trusted,
        decided_at,
    }
}

/// Builds the record written without asking when the Git configuration has
/// nothing to decide. Provider configuration the user never saw stays
/// undecided, so its digest is recorded only when it is empty too.
pub fn automatic_trust_record(
    configuration: &FolderConfiguration,
    decided_at: UtcTimestamp,
) -> WorkingFolderTrustRecord {
    let mut record = trust_record(configuration, true, decided_at);
    if !configuration.provider_is_empty {
        record.provider_configuration_digest = String::new();
    }
    record
}

/// Error returned when a user Git action or a provider start needs a trust
/// decision first. The details carry the folder so the caller can ask and
/// retry.
pub fn trust_decision_required_error(working_folder_id: &ProjectWorkingFolderId) -> ChatError {
    let mut error = ChatError::new(
        ChatErrorCode::TrustDecisionRequired,
        "Decide whether to trust this folder's repository and provider configuration",
        true,
    );
    error.details = Some(Box::new(serde_json::json!({
        "workingFolderId": working_folder_id.as_str(),
    })));
    error
}

/// Reason a provider with no verified restriction cannot start in a folder
/// whose project configuration this device has not trusted.
pub const PROJECT_CONFIGURATION_TRUST_REQUIRED_REASON: &str = "This provider cannot skip project configuration, so it runs here only after this device trusts the folder in Project settings";
/// Reason a provider with no verified restriction cannot start in a worktree
/// whose project configuration no decision about the bound folder can cover.
const WORKTREE_PROJECT_CONFIGURATION_REFUSED_REASON: &str = "This provider cannot skip project configuration, and a decision about the folder does not cover what changed in this worktree. Remove or restore these files, copy them to the folder and trust it, or use a new worktree";
/// Reason a provider cannot start where project configuration it loads holds
/// more than the trust digest can read.
const EXCEEDED_PROJECT_CONFIGURATION_REASON: &str = "This provider loads project configuration that holds more files, deeper folders, or larger files than this device can check, so it cannot start here. Remove what it does not need from these paths, such as installed packages, or use another provider";
/// Most file names a project configuration refusal lists.
const MAX_REFUSED_PATHS_LISTED: usize = 8;
/// Longest file name, in characters, that the refusal lists whole.
const MAX_REFUSED_PATH_CHARACTERS: usize = 120;

/// Error returned when a provider that cannot enforce a restricted launch
/// would start in a folder holding configuration nobody trusted. It keeps the
/// code and details of [`trust_decision_required_error`] so a user start can
/// ask and retry, and the message becomes the reason of a failed assignment,
/// which replicates, so the folder-controlled names in it stay bounded.
pub fn project_configuration_trust_required_error(
    working_folder_id: &ProjectWorkingFolderId,
    launch: &ProviderConfigurationEntries,
) -> ChatError {
    let listed = refused_paths_text(&launch.paths().collect::<Vec<_>>());
    let mut error = trust_decision_required_error(working_folder_id);
    error.message = format!("{PROJECT_CONFIGURATION_TRUST_REQUIRED_REASON}: {listed}");
    error
}

/// Error returned when a provider that cannot enforce a restricted launch
/// would start in a worktree whose configuration `root` does not cover. A
/// decision about the folder cannot settle this, so the details name no folder
/// to ask about, and the message gives the recovery. It becomes the reason of
/// a failed assignment, like [`project_configuration_trust_required_error`].
pub fn worktree_project_configuration_refused_error(
    root: &ProviderConfigurationEntries,
    launch: &ProviderConfigurationEntries,
) -> ChatError {
    let listed = refused_paths_text(&launch.uncovered_paths(root).collect::<Vec<_>>());
    ChatError::new(
        ChatErrorCode::TrustDecisionRequired,
        format!("{WORKTREE_PROJECT_CONFIGURATION_REFUSED_REASON}: {listed}"),
        true,
    )
}

/// Error returned when a provider would load covered paths whose content
/// passed the digest bounds, so no decision can vouch for it. Trusting the
/// folder cannot settle this, so the details name no folder to ask about.
/// `paths` are fixed covered paths, after `../` for a parent folder, and not
/// folder-controlled names.
pub fn exceeded_project_configuration_error(paths: &[&str]) -> ChatError {
    ChatError::new(
        ChatErrorCode::ConfigurationInvalid,
        format!(
            "{EXCEEDED_PROJECT_CONFIGURATION_REASON}: {}",
            paths.join(", ")
        ),
        true,
    )
}

/// Lists folder-controlled file names within the refusal bounds.
fn refused_paths_text(paths: &[&str]) -> String {
    let listed = paths
        .iter()
        .take(MAX_REFUSED_PATHS_LISTED)
        .map(|path| refused_path_label(path))
        .collect::<Vec<_>>()
        .join(", ");
    let remaining = paths.len().saturating_sub(MAX_REFUSED_PATHS_LISTED);
    if remaining > 0 {
        format!("{listed}, and {remaining} more")
    } else {
        listed
    }
}

fn refused_path_label(path: &str) -> String {
    let mut label: String = path
        .chars()
        .take(MAX_REFUSED_PATH_CHARACTERS)
        .map(|character| {
            if character.is_control() {
                char::REPLACEMENT_CHARACTER
            } else {
                character
            }
        })
        .collect();
    if path.chars().count() > MAX_REFUSED_PATH_CHARACTERS {
        label.push('…');
    }
    label
}

pub fn resolve_workspace_relative_path(
    authorized: &AuthorizedWorkingFolder,
    relative_path: &str,
) -> ChatResult<PathBuf> {
    let relative = Path::new(relative_path);
    if relative.as_os_str().is_empty() || relative.is_absolute() {
        return Err(path_validation_error());
    }
    for component in relative.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(path_validation_error());
        }
    }
    let resolved = fs::canonicalize(authorized.canonical_path.join(relative)).map_err(|_| {
        ChatError::new(
            ChatErrorCode::NotFound,
            "Workspace path does not exist",
            true,
        )
    })?;
    if !resolved.starts_with(&authorized.canonical_path) {
        return Err(ChatError::new(
            ChatErrorCode::Permission,
            "Workspace path resolves outside the bound folder",
            false,
        ));
    }
    Ok(resolved)
}

pub fn workspace_read(
    workspace: ProjectWorkingFolder,
    scope: &WorkingFolderDeviceScope,
) -> ChatResult<ProjectWorkingFolderRead> {
    let trust = WorkingFolderTrustState::recorded(scope, &workspace.id);
    let binding = scope.bindings.get(&workspace.id);
    let (binding_status, current_branch) = match binding {
        None => (WorkingFolderBindingStatus::Unbound, None),
        Some(binding) => match canonical_existing_directory(Path::new(&binding.canonical_path)) {
            Err(_) => (WorkingFolderBindingStatus::Missing, None),
            Ok(path) => {
                let path_matches =
                    path_to_string(&path).ok().as_deref() == Some(binding.canonical_path.as_str());
                let filesystem_matches = filesystem_identity(&path, b"working-folder")
                    .is_ok_and(|current| current == binding.filesystem_identity);
                if path_matches && filesystem_matches {
                    let branch = probe_repository(&path).ok().and_then(|probe| {
                        repository_matches_binding(&workspace, binding, &probe)
                            .then_some(probe.current_branch)
                            .flatten()
                    });
                    (WorkingFolderBindingStatus::Available, branch)
                } else {
                    (WorkingFolderBindingStatus::RepositoryMismatch, None)
                }
            }
        },
    };
    Ok(ProjectWorkingFolderRead {
        working_folder: workspace,
        binding_status,
        canonical_path: binding.map(|value| value.canonical_path.clone()),
        last_verified_at: binding.map(|value| value.last_verified_at.clone()),
        current_branch,
        trust,
    })
}

pub fn repository_matches_binding(
    workspace: &ProjectWorkingFolder,
    binding: &ProjectWorkingFolderBindingState,
    probe: &RepositoryProbe,
) -> bool {
    if binding.repository_kind != probe.kind || workspace.repository_kind != probe.kind {
        return false;
    }
    match probe.kind {
        RepositoryKind::None => {
            binding.repository_identity.is_none() && workspace.repository_identity.is_none()
        }
        RepositoryKind::Git => {
            if binding.repository_identity != workspace.repository_identity
                || workspace.repository_identity.is_none()
            {
                return false;
            }
            binding.repository_storage_identity.as_deref() == probe.identity.as_deref()
                && binding.repository_storage_identity.is_some()
        }
    }
}

pub fn initialized_repository_identity(
    workspace: &ProjectWorkingFolder,
    binding: &ProjectWorkingFolderBindingState,
    probe: &RepositoryProbe,
) -> Option<String> {
    if workspace.repository_kind != RepositoryKind::None
        || workspace.repository_identity.is_some()
        || probe.kind != RepositoryKind::Git
    {
        return None;
    }
    let transition_is_unrecorded = binding.repository_kind == RepositoryKind::None;
    let transition_was_partially_recorded = binding.repository_kind == RepositoryKind::Git
        && binding.repository_storage_identity == probe.identity;
    if !transition_is_unrecorded && !transition_was_partially_recorded {
        return None;
    }
    binding
        .repository_identity
        .clone()
        .or_else(|| probe.compatibility_identity.clone())
}

pub fn canonical_existing_directory(path: &Path) -> ChatResult<PathBuf> {
    if !path.is_absolute() {
        return Err(ChatError::validation(
            "workspacePath",
            "Project working-folder path must be absolute",
        ));
    }
    let metadata = fs::metadata(path).map_err(|_| {
        ChatError::new(
            ChatErrorCode::NotFound,
            "Project working folder is missing or unreadable",
            true,
        )
    })?;
    if !metadata.is_dir() {
        return Err(ChatError::validation(
            "workspacePath",
            "Project working-folder path must be a directory",
        ));
    }
    fs::canonicalize(path).map_err(|_| {
        ChatError::new(
            ChatErrorCode::Permission,
            "Project working folder could not be canonicalized",
            true,
        )
    })
}

pub fn probe_repository(path: &Path) -> ChatResult<RepositoryProbe> {
    let git_entry = path.join(".git");
    let metadata = match fs::symlink_metadata(&git_entry) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RepositoryProbe {
                kind: RepositoryKind::None,
                identity: None,
                compatibility_identity: None,
                current_branch: None,
            });
        }
        Err(_) => {
            return Err(ChatError::new(
                ChatErrorCode::Permission,
                "Repository metadata is unreadable",
                true,
            ));
        }
    };
    if metadata.file_type().is_symlink() {
        return Err(ChatError::new(
            ChatErrorCode::Permission,
            "Repository metadata cannot be a symbolic link",
            false,
        ));
    }
    let git_directory = if metadata.is_dir() {
        fs::canonicalize(&git_entry).map_err(|_| repository_probe_error())?
    } else if metadata.is_file() {
        resolve_git_directory_file(path, &git_entry)?
    } else {
        return Err(repository_probe_error());
    };
    let common_directory = resolve_git_common_directory(&git_directory)?;
    let config_path = common_directory.join("config");
    let config_metadata = fs::metadata(&config_path).map_err(|_| repository_probe_error())?;
    if !config_metadata.is_file() || config_metadata.len() > MAX_GIT_CONFIG_BYTES {
        return Err(repository_probe_error());
    }
    let config = fs::read_to_string(&config_path).map_err(|_| repository_probe_error())?;
    let current_branch = read_current_branch(&git_directory)?;
    let remote = origin_remote(&config).map(normalize_remote_identity);
    let mut hasher = Sha256::new();
    hasher.update(b"ganbaru-chat-repository-v1\0");
    match remote.filter(|value| !value.is_empty()) {
        Some(remote) => hasher.update(remote.as_bytes()),
        None => {
            hasher.update(b"device-local\0");
            hasher.update(path.as_os_str().as_encoded_bytes());
        }
    }
    Ok(RepositoryProbe {
        kind: RepositoryKind::Git,
        identity: Some(filesystem_identity(&common_directory, b"git-storage")?),
        compatibility_identity: Some(format!("git-sha256:{}", hex_digest(hasher.finalize()))),
        current_branch,
    })
}

fn resolve_git_common_directory(git_directory: &Path) -> ChatResult<PathBuf> {
    let common_file = git_directory.join("commondir");
    let metadata = match fs::symlink_metadata(&common_file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(git_directory.to_path_buf());
        }
        Err(_) => return Err(repository_probe_error()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 4_096 {
        return Err(repository_probe_error());
    }
    let contents = fs::read_to_string(&common_file).map_err(|_| repository_probe_error())?;
    let raw_path = contents.trim();
    if raw_path.is_empty() || raw_path.chars().any(char::is_control) {
        return Err(repository_probe_error());
    }
    let configured = Path::new(raw_path);
    let candidate = if configured.is_absolute() {
        configured.to_path_buf()
    } else {
        git_directory.join(configured)
    };
    let common = fs::canonicalize(candidate).map_err(|_| repository_probe_error())?;
    let metadata = fs::metadata(&common).map_err(|_| repository_probe_error())?;
    if !metadata.is_dir() {
        return Err(repository_probe_error());
    }
    Ok(common)
}

fn read_current_branch(git_directory: &Path) -> ChatResult<Option<String>> {
    let head_path = git_directory.join("HEAD");
    let metadata = fs::metadata(&head_path).map_err(|_| repository_probe_error())?;
    if !metadata.is_file() || metadata.len() > 4_096 {
        return Err(repository_probe_error());
    }
    let head = fs::read_to_string(head_path).map_err(|_| repository_probe_error())?;
    let Some(reference) = head.trim().strip_prefix("ref: refs/heads/") else {
        return Ok(None);
    };
    if reference.is_empty() || reference.chars().any(char::is_control) {
        return Err(repository_probe_error());
    }
    Ok(Some(reference.to_string()))
}

fn resolve_git_directory_file(worktree: &Path, git_file: &Path) -> ChatResult<PathBuf> {
    let metadata = fs::metadata(git_file).map_err(|_| repository_probe_error())?;
    if metadata.len() > 4_096 {
        return Err(repository_probe_error());
    }
    let contents = fs::read_to_string(git_file).map_err(|_| repository_probe_error())?;
    let raw_path = contents
        .trim()
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(repository_probe_error)?;
    let path = Path::new(raw_path);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        worktree.join(path)
    };
    fs::canonicalize(path).map_err(|_| repository_probe_error())
}

fn origin_remote(config: &str) -> Option<&str> {
    let mut in_origin = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_origin = trimmed.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if in_origin {
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            if key.trim().eq_ignore_ascii_case("url") {
                return Some(value.trim());
            }
        }
    }
    None
}

fn normalize_remote_identity(remote: &str) -> String {
    let trimmed = remote.trim();
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, remainder)| remainder)
        .unwrap_or(trimmed);
    let without_user = without_scheme
        .rsplit_once('@')
        .map(|(_, remainder)| remainder)
        .unwrap_or(without_scheme);
    without_user
        .replace(':', "/")
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase()
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    use std::fmt::Write;
    bytes
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        })
}

#[cfg(unix)]
pub fn filesystem_identity(path: &Path, domain: &[u8]) -> ChatResult<String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW);
    let directory = options.open(path).map_err(|_| folder_identity_error())?;
    let metadata = directory.metadata().map_err(|_| folder_identity_error())?;
    Ok(hashed_filesystem_identity(
        domain,
        &metadata.dev().to_le_bytes(),
        &metadata.ino().to_le_bytes(),
    ))
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Retained unsafe boundary; see docs/data/security/unsafe-rust.md."
)]
pub fn filesystem_identity(path: &Path, domain: &[u8]) -> ChatResult<String> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle,
    };

    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0);
    let directory = options.open(path).map_err(|_| folder_identity_error())?;
    let metadata = directory.metadata().map_err(|_| folder_identity_error())?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(folder_identity_error());
    }
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `directory` owns a live directory handle for the call and
    // `information` is an initialized, exclusively borrowed output buffer of
    // the exact type required. The API neither retains the pointer nor closes
    // or otherwise assumes ownership of the handle.
    unsafe { GetFileInformationByHandle(HANDLE(directory.as_raw_handle()), &mut information) }
        .map_err(|_| folder_identity_error())?;
    let file_index =
        (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow);
    Ok(hashed_filesystem_identity(
        domain,
        &information.dwVolumeSerialNumber.to_le_bytes(),
        &file_index.to_le_bytes(),
    ))
}

#[cfg(not(any(unix, windows)))]
pub fn filesystem_identity(path: &Path, domain: &[u8]) -> ChatResult<String> {
    let canonical = fs::canonicalize(path).map_err(|_| folder_identity_error())?;
    Ok(hashed_filesystem_identity(
        domain,
        b"canonical-path",
        canonical.to_string_lossy().as_bytes(),
    ))
}

fn hashed_filesystem_identity(domain: &[u8], first: &[u8], second: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ganbaru-filesystem-identity-v1\0");
    hasher.update(domain);
    hasher.update(b"\0");
    hasher.update(first);
    hasher.update(b"\0");
    hasher.update(second);
    format!("filesystem-sha256:{}", hex_digest(hasher.finalize()))
}

fn now_timestamp() -> ChatResult<UtcTimestamp> {
    let now: chrono::DateTime<Utc> = std::time::SystemTime::now().into();
    UtcTimestamp::new(now.to_rfc3339_opts(SecondsFormat::Millis, true))
        .map_err(|_| ChatError::new(ChatErrorCode::Internal, "create Chat timestamp", false))
}

fn path_to_string(path: &Path) -> ChatResult<String> {
    path.to_str().map(ToOwned::to_owned).ok_or_else(|| {
        ChatError::validation(
            "workspacePath",
            "Project working-folder path contains unsupported characters",
        )
    })
}

fn repository_mismatch_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ConfigurationInvalid,
        "The selected folder belongs to a different repository. Rebind the project working folder or add it separately.",
        true,
    )
}

fn folder_identity_mismatch_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ConfigurationInvalid,
        "The project working folder was replaced. Locate or recreate it before continuing.",
        true,
    )
}

fn folder_identity_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "Project working-folder identity could not be verified",
        true,
    )
}

fn repository_probe_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::ConfigurationInvalid,
        "Git repository metadata is invalid or unreadable",
        true,
    )
}

fn path_validation_error() -> ChatError {
    ChatError::validation(
        "relativePath",
        "Workspace paths must be normalized relative paths",
    )
}
