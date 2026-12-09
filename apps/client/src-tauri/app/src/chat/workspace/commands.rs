//! Tauri commands for project-owned working-folder management.

use super::{
    AuthorizedWorkingFolder, CreateProjectWorkingFolderRequest, ProjectConfigurationCheck,
    ProjectWorkingFolder, ProjectWorkingFolderRead, TrustDecisionCheck,
    WorkingFolderAuthorizationOperation, WorkingFolderKind, authorize_workspace,
    automatic_trust_record, check_project_configuration, check_trust_decision,
    ensure_managed_working_folder_binding, exceeded_project_configuration_error,
    filesystem_identity, initialized_repository_identity, open_authorized_workspace,
    prepare_workspace_binding, probe_repository, project_configuration_trust_required_error,
    remove_active_device_binding, store_active_device_binding, trust_decision_required_error,
    trust_record, validate_external_folder_outside_vault, workspace_read,
    worktree_project_configuration_refused_error,
};
use crate::chat::revocation::ActiveRunSelector;
use crate::db;
use crate::projects::guard as project_guard;
use crate::projects::working_folders::{
    WorkingFolderDeviceScope, read_active_working_folder_scope, update_active_working_folder_scope,
};
use chrono::{SecondsFormat, Utc};
use ganbaru_chat::git::hardened::{
    GitFolderTrust, ProviderConfigurationEntries, folder_configuration,
    provider_configuration_entries,
};
use ganbaru_chat::repository::workspaces as repository;
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ProjectConfigurationAccess,
    ProjectConfigurationRestriction, ProjectWorkingFolderId, ProviderConfigurationPath,
    UtcTimestamp,
};
use ganbaru_working_folders::WorkingFolderTrustRecord;
use sqlx::SqlitePool;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Manager, Runtime};
use tauri_plugin_dialog::{
    DialogExt, FilePath, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

const MAX_PENDING_FOLDER_SELECTIONS: usize = 64;

#[derive(Clone)]
struct FolderSelectionReceipt {
    id: String,
    project_id: String,
    working_folder_id: Option<ProjectWorkingFolderId>,
    vault_root: PathBuf,
    path: PathBuf,
    filesystem_identity: String,
}

/// Bounded, device-local native selections retained until settings explicitly applies them.
#[derive(Default)]
pub struct ProjectWorkingFolderSelections(Mutex<VecDeque<FolderSelectionReceipt>>);

impl ProjectWorkingFolderSelections {
    /// Keep native receipts bounded without persisting them in the vault or device config.
    fn insert(&self, receipt: FolderSelectionReceipt) -> ChatResult<()> {
        let mut selections = self.0.lock().map_err(|_| selection_registry_error())?;
        while selections.len() >= MAX_PENDING_FOLDER_SELECTIONS {
            selections.pop_front();
        }
        selections.push_back(receipt);
        Ok(())
    }

    /// Resolve only receipts authorized for this project, target, and active vault.
    fn read(
        &self,
        selection_id: &str,
        project_id: &str,
        working_folder_id: Option<&ProjectWorkingFolderId>,
        vault_root: &Path,
    ) -> ChatResult<FolderSelectionReceipt> {
        let selections = self.0.lock().map_err(|_| selection_registry_error())?;
        selections
            .iter()
            .find(|receipt| receipt.id == selection_id)
            .filter(|receipt| {
                receipt.project_id == project_id
                    && receipt.working_folder_id.as_ref() == working_folder_id
                    && receipt.vault_root == vault_root
            })
            .cloned()
            .ok_or_else(|| {
                ChatError::validation(
                    "selectionId",
                    "Choose this working folder again before saving",
                )
            })
    }
}

fn selection_registry_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "Pending project working-folder selections could not be accessed",
        true,
    )
}

/// A preview contains an opaque native authorization receipt, never a persisted binding.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorkingFolderSelectionRead {
    selection_id: String,
    canonical_path: String,
    display_name: String,
}

/// Select an external path without changing project configuration, bindings, or terminals.
#[tauri::command]
pub async fn projects_pick_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
    working_folder_id: Option<ProjectWorkingFolderId>,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderSelectionRead>> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let vault_root = crate::vault::active_vault_path(&app).map_err(device_state_error)?;
    if let Some(id) = &working_folder_id {
        let workspace = repository::read_workspace(&pool, id).await?;
        if workspace.project_id != project_id || workspace.kind != WorkingFolderKind::External {
            return Err(ChatError::validation(
                "workingFolderId",
                "Only this project's external folders can be rebound",
            ));
        }
    }
    let start = working_folder_id
        .as_ref()
        .and_then(|id| workspace_picker_start_directory(&app, id));
    let Some(selection) = pick_workspace_folder(&app, &title, start).await? else {
        return Ok(None);
    };
    validate_external_folder_outside_vault(&app, &selection)?;
    let path = std::fs::canonicalize(selection).map_err(|_| {
        ChatError::validation(
            "workingFolderPath",
            "Selected working folder is unavailable",
        )
    })?;
    let canonical_path = path
        .to_str()
        .ok_or_else(|| {
            ChatError::validation("workingFolderPath", "Selected path is not valid UTF-8")
        })?
        .to_string();
    let display_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("External folder")
        .to_string();
    let id = crate::chat::internal_mcp::generate_opaque_handle("working-folder-selection")?;
    let receipt = FolderSelectionReceipt {
        id: id.clone(),
        project_id,
        working_folder_id,
        path,
        vault_root,
        filesystem_identity: filesystem_identity(Path::new(&canonical_path), b"working-folder")?,
    };
    let registry = app.state::<ProjectWorkingFolderSelections>();
    registry.insert(receipt)?;
    Ok(Some(ProjectWorkingFolderSelectionRead {
        selection_id: id,
        canonical_path,
        display_name,
    }))
}

/// Apply a native selection only to the project and folder for which it was authorized.
fn selected_folder_path(
    app: &tauri::AppHandle,
    selection_id: &str,
    project_id: &str,
    working_folder_id: Option<&ProjectWorkingFolderId>,
) -> ChatResult<PathBuf> {
    let vault_root = crate::vault::active_vault_path(app).map_err(device_state_error)?;
    let registry = app.state::<ProjectWorkingFolderSelections>();
    let receipt = registry.read(selection_id, project_id, working_folder_id, &vault_root)?;
    if filesystem_identity(&receipt.path, b"working-folder")? != receipt.filesystem_identity {
        return Err(ChatError::validation(
            "workingFolderPath",
            "The selected folder changed before Save. Choose it again",
        ));
    }
    Ok(receipt.path)
}

/// Create an external association from a staged native selection, retaining its draft identity.
#[tauri::command]
pub async fn projects_add_selected_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    request: CreateProjectWorkingFolderRequest,
    selection_id: String,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let selection = selected_folder_path(&app, &selection_id, &request.project_id, None)?;
    add_external_workspace(&app, &pool, request, &selection).await
}

/// Rebind an existing external folder only when Save applies its staged native selection.
#[tauri::command]
pub async fn projects_bind_selected_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    selection_id: String,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let workspace = repository::read_workspace(&pool, &working_folder_id).await?;
    let selection = selected_folder_path(
        &app,
        &selection_id,
        &workspace.project_id,
        Some(&working_folder_id),
    )?;
    bind_workspace(&app, &pool, workspace, &selection).await
}

#[tauri::command]
pub async fn projects_list_working_folders(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<Vec<ProjectWorkingFolderRead>> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let workspaces = repository::list_workspaces(&pool).await?;
    let mut reconciled = Vec::with_capacity(workspaces.len());
    for workspace in workspaces {
        bind_managed_folders_for_listing(&app, &pool, [&workspace]).await;
        reconciled.push(reconcile_working_folder_binding(&app, &pool, workspace).await?);
    }
    let scope = read_active_working_folder_scope(&app).map_err(device_state_error)?;
    reconciled
        .into_iter()
        .map(|workspace| workspace_read(workspace, &scope))
        .collect()
}

#[tauri::command]
pub async fn projects_list_working_folders_cached(
    app: tauri::AppHandle,
    db_url: String,
) -> ChatResult<Vec<ProjectWorkingFolderRead>> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let workspaces = repository::list_workspaces(&pool).await?;
    let mut scope = read_active_working_folder_scope(&app).map_err(device_state_error)?;
    for workspace in &workspaces {
        if workspace.kind == WorkingFolderKind::Managed
            && !scope.bindings.contains_key(&workspace.id)
        {
            bind_managed_folders_for_listing(&app, &pool, [workspace]).await;
            scope = read_active_working_folder_scope(&app).map_err(device_state_error)?;
        }
    }
    workspaces
        .into_iter()
        .map(|workspace| workspace_read(workspace, &scope))
        .collect()
}

/// Binds managed folders while listing. A folder that cannot be bound stays unbound and is
/// listed with that state, so one unusable row never hides the others.
pub(crate) async fn bind_managed_folders_for_listing<'folder, R: Runtime>(
    app: &tauri::AppHandle<R>,
    pool: &SqlitePool,
    folders: impl IntoIterator<Item = &'folder ProjectWorkingFolder>,
) {
    for folder in folders {
        if let Err(error) = ensure_managed_working_folder_binding(app, pool, folder).await {
            eprintln!(
                "Managed working folder {} was left unbound: {}",
                folder.id, error.message
            );
        }
    }
}

pub(crate) async fn reconcile_working_folder_binding_for_id(
    app: &tauri::AppHandle,
    db_url: &str,
    working_folder_id: &ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolder> {
    let pool = chat_pool(app.clone(), db_url.to_string()).await?;
    let workspace = repository::read_workspace(&pool, working_folder_id).await?;
    reconcile_working_folder_binding(app, &pool, workspace).await
}

pub(crate) async fn authorize_working_folder<R: Runtime>(
    app: &tauri::AppHandle<R>,
    pool: &SqlitePool,
    working_folder_id: &ProjectWorkingFolderId,
    operation: WorkingFolderAuthorizationOperation,
) -> ChatResult<AuthorizedWorkingFolder> {
    let workspace = repository::read_workspace(pool, working_folder_id).await?;
    let workspace = reconcile_working_folder_binding(app, pool, workspace).await?;
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    let authorized = authorize_workspace(&workspace, &scope, operation)?;
    if operation != WorkingFolderAuthorizationOperation::GitUser {
        return Ok(authorized);
    }
    require_trust_decision(app, &scope, authorized).await
}

/// Lets a user Git action run only after this device decided whether to trust
/// the folder's current Git configuration. A folder with nothing to decide is
/// recorded as trusted without asking, so ordinary repositories never prompt.
async fn require_trust_decision<R: Runtime>(
    app: &tauri::AppHandle<R>,
    scope: &WorkingFolderDeviceScope,
    mut authorized: AuthorizedWorkingFolder,
) -> ChatResult<AuthorizedWorkingFolder> {
    let configuration = folder_configuration(authorized.canonical_path.clone()).await?;
    match check_trust_decision(scope, &authorized.working_folder_id, &configuration) {
        TrustDecisionCheck::Decided => Ok(authorized),
        TrustDecisionCheck::Required => {
            Err(trust_decision_required_error(&authorized.working_folder_id))
        }
        TrustDecisionCheck::NothingToDecide => {
            store_trust_record(
                app,
                &authorized.working_folder_id,
                automatic_trust_record(&configuration, now_timestamp()?),
            )?;
            authorized.git_trust = GitFolderTrust::Trusted(configuration.git);
            Ok(authorized)
        }
    }
}

/// Settles whether a provider started in `launch` may load project provider
/// configuration. `root` is the bound folder the trust record describes; for a
/// worktree environment `launch` differs from it. When no decision covers the
/// folder's current provider configuration, `undecided` chooses between
/// failing with [`trust_decision_required_error`] so the user can decide and
/// retry, and starting restricted for turns nobody is present to answer. A
/// provider whose `restriction` is unavailable never starts restricted in a
/// launch folder that holds configuration. `reads` lists the covered paths the
/// provider loads; one of them past the digest bounds refuses the start
/// whenever the provider would load it.
pub async fn settle_project_configuration<R: Runtime>(
    app: &tauri::AppHandle<R>,
    root: &Path,
    mut launch: AuthorizedWorkingFolder,
    undecided: UndecidedProjectConfiguration,
    restriction: ProjectConfigurationRestriction,
    reads: &[ProviderConfigurationPath],
) -> ChatResult<AuthorizedWorkingFolder> {
    let root_entries = provider_configuration_entries(root.to_path_buf()).await?;
    let launch_entries = if launch.canonical_path == root {
        root_entries.clone()
    } else {
        provider_configuration_entries(launch.canonical_path.clone()).await?
    };
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    launch.project_configuration = resolve_loaded_project_configuration(
        &scope,
        &launch.working_folder_id,
        &root_entries,
        &launch_entries,
        undecided,
        restriction,
        reads,
    )?;
    Ok(launch)
}

/// Resolves the access of one provider start as
/// [`resolve_project_configuration`] does, and refuses it when the provider
/// would load a path of `reads` that passed the digest bounds in `launch`. No
/// decision covers that content, so a provider with no restricted launch is
/// refused before any question, and an enforcing one only when trusted.
fn resolve_loaded_project_configuration(
    scope: &WorkingFolderDeviceScope,
    working_folder_id: &ProjectWorkingFolderId,
    root: &ProviderConfigurationEntries,
    launch: &ProviderConfigurationEntries,
    undecided: UndecidedProjectConfiguration,
    restriction: ProjectConfigurationRestriction,
    reads: &[ProviderConfigurationPath],
) -> ChatResult<ProjectConfigurationAccess> {
    if restriction == ProjectConfigurationRestriction::Unavailable {
        refuse_exceeded_project_configuration(launch, reads)?;
    }
    let access = resolve_project_configuration(
        scope,
        working_folder_id,
        root,
        launch,
        undecided,
        restriction,
    )?;
    if access == ProjectConfigurationAccess::Trusted {
        refuse_exceeded_project_configuration(launch, reads)?;
    }
    Ok(access)
}

fn refuse_exceeded_project_configuration(
    launch: &ProviderConfigurationEntries,
    reads: &[ProviderConfigurationPath],
) -> ChatResult<()> {
    let exceeded = launch
        .exceeded_paths(reads)
        .map(ProviderConfigurationPath::relative_path)
        .collect::<Vec<_>>();
    if exceeded.is_empty() {
        Ok(())
    } else {
        Err(exceeded_project_configuration_error(&exceeded))
    }
}

/// Decides the project configuration access of one provider start from this
/// device's trust record, refusing a restricted start the provider cannot
/// enforce while `launch` holds configuration. A worktree holding entries
/// `root` does not cover is refused before any question, because no decision
/// about the bound folder can admit them.
fn resolve_project_configuration(
    scope: &WorkingFolderDeviceScope,
    working_folder_id: &ProjectWorkingFolderId,
    root: &ProviderConfigurationEntries,
    launch: &ProviderConfigurationEntries,
    undecided: UndecidedProjectConfiguration,
    restriction: ProjectConfigurationRestriction,
) -> ChatResult<ProjectConfigurationAccess> {
    if restriction == ProjectConfigurationRestriction::Unavailable && !launch.is_covered_by(root) {
        return Err(worktree_project_configuration_refused_error(root, launch));
    }
    let access = match check_project_configuration(scope, working_folder_id, root, launch) {
        ProjectConfigurationCheck::Decided(access) => access,
        ProjectConfigurationCheck::Required => match undecided {
            UndecidedProjectConfiguration::Ask => {
                return Err(trust_decision_required_error(working_folder_id));
            }
            UndecidedProjectConfiguration::Restrict => ProjectConfigurationAccess::Restricted,
        },
    };
    if access == ProjectConfigurationAccess::Restricted
        && restriction == ProjectConfigurationRestriction::Unavailable
        && !launch.is_empty()
    {
        return Err(project_configuration_trust_required_error(
            working_folder_id,
            launch,
        ));
    }
    Ok(access)
}

/// What a provider start does when no decision covers the folder's project
/// provider configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UndecidedProjectConfiguration {
    /// A user started the turn and can decide before it retries.
    Ask,
    /// An unattended turn starts without project configuration.
    Restrict,
}

fn store_trust_record<R: Runtime>(
    app: &tauri::AppHandle<R>,
    working_folder_id: &ProjectWorkingFolderId,
    record: WorkingFolderTrustRecord,
) -> ChatResult<()> {
    update_active_working_folder_scope(app, |scope| {
        scope.trust.insert(working_folder_id.clone(), record);
        Ok(())
    })
    .map_err(device_state_error)
}

async fn reconcile_working_folder_binding<R: Runtime>(
    app: &tauri::AppHandle<R>,
    pool: &SqlitePool,
    workspace: ProjectWorkingFolder,
) -> ChatResult<ProjectWorkingFolder> {
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    let Some(existing_binding) = scope.bindings.get(&workspace.id) else {
        return Ok(workspace);
    };
    let Ok(canonical_path) = std::fs::canonicalize(&existing_binding.canonical_path) else {
        return Ok(workspace);
    };
    if canonical_path.to_str() != Some(existing_binding.canonical_path.as_str()) {
        return Ok(workspace);
    }
    let Ok(current_filesystem_identity) = filesystem_identity(&canonical_path, b"working-folder")
    else {
        return Ok(workspace);
    };
    if existing_binding.filesystem_identity != current_filesystem_identity {
        return Ok(workspace);
    }
    let Ok(probe) = probe_repository(&canonical_path) else {
        return Ok(workspace);
    };
    let repository_transition_identity =
        initialized_repository_identity(&workspace, existing_binding, &probe);

    if let Some(logical_identity) = repository_transition_identity {
        // The repository identity is a shared value of a shared project's folder. A person who
        // may not change the folder leaves the transition unrecorded, binding included, so a
        // device of someone who may records it later instead of this device holding a change
        // the space refuses.
        if project_guard::require_folder(pool, workspace.id.as_str())
            .await
            .is_err()
        {
            return Ok(workspace);
        }
        let mut binding = existing_binding.clone();
        binding.repository_kind = probe.kind;
        binding.repository_identity = Some(logical_identity.clone());
        binding.repository_storage_identity = probe.identity.clone();
        binding.last_verified_at = now_timestamp()?;
        store_active_device_binding(app, &workspace.id, binding)?;
        return repository::set_workspace_repository(
            pool,
            &workspace.id,
            probe.kind,
            Some(&logical_identity),
            &now_timestamp()?,
        )
        .await;
    }
    Ok(workspace)
}

#[tauri::command]
pub async fn projects_add_external_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    request: CreateProjectWorkingFolderRequest,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let Some(selection) = pick_workspace_folder(&app, &title, None).await? else {
        return Ok(None);
    };
    add_external_workspace(&app, &pool, request, &selection)
        .await
        .map(Some)
}

/// Validate an external selection again at Save and resume incomplete creation by stable identity.
async fn add_external_workspace(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    mut request: CreateProjectWorkingFolderRequest,
    selection: &Path,
) -> ChatResult<ProjectWorkingFolderRead> {
    project_guard::require_external_folder_allowed(pool, &request.project_id)
        .await
        .map_err(guard_refusal)?;
    if request.display_name.trim().is_empty() {
        request.display_name = selection
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("External folder")
            .to_string();
    }
    validate_external_folder_outside_vault(app, selection)?;
    ensure_unique_project_path(pool, app, &request.project_id, Some(&request.id), selection)
        .await?;
    let existing = repository::list_workspaces(pool)
        .await?
        .into_iter()
        .find(|workspace| workspace.id == request.id);
    let workspace = if let Some(workspace) = existing {
        if workspace.project_id != request.project_id
            || workspace.kind != WorkingFolderKind::External
            || workspace.archived_at.is_some()
        {
            return Err(ChatError::validation(
                "workingFolderId",
                "Working folder identity belongs to another association",
            ));
        }
        workspace
    } else {
        repository::create_workspace(pool, &request, &now_timestamp()?).await?
    };
    let (probe, binding) = prepare_workspace_binding(&workspace, selection)?;
    let workspace = if probe.kind == ganbaru_chat_contracts::models::RepositoryKind::Git {
        repository::set_workspace_repository(
            pool,
            &workspace.id,
            probe.kind,
            probe.compatibility_identity.as_deref(),
            &now_timestamp()?,
        )
        .await?
    } else {
        workspace
    };
    store_active_device_binding(app, &workspace.id, binding)?;
    read_workspace(app, workspace)
}

#[tauri::command]
pub async fn projects_rename_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    display_name: String,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    project_guard::require_folder(&pool, working_folder_id.as_str())
        .await
        .map_err(guard_refusal)?;
    let workspace = repository::rename_workspace(
        &pool,
        &working_folder_id,
        &display_name,
        expected_revision,
        &now_timestamp()?,
    )
    .await?;
    read_workspace(&app, workspace)
}

#[tauri::command]
pub async fn projects_locate_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    pick_and_bind_workspace(&app, &db_url, &working_folder_id, &title).await
}

#[tauri::command]
pub async fn projects_rebind_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    title: String,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    pick_and_bind_workspace(&app, &db_url, &working_folder_id, &title).await
}

#[tauri::command]
pub async fn projects_unbind_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let workspace = repository::read_workspace(&pool, &working_folder_id).await?;
    if workspace.kind == WorkingFolderKind::Managed {
        return Err(ChatError::validation(
            "workingFolderId",
            "Managed project working folders cannot be unbound",
        ));
    }
    app.state::<crate::chat::terminal::ChatTerminalRegistry>()
        .shutdown_workspace(&working_folder_id)?;
    remove_active_device_binding(&app, &working_folder_id)?;
    crate::chat::revocation::revoke_and_stop_active_runs(
        &app,
        &pool,
        ActiveRunSelector::WorkingFolder(&working_folder_id),
        "The working folder was unbound",
    )
    .await?;
    read_workspace(&app, workspace)
}

#[tauri::command]
pub async fn projects_archive_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    set_workspace_archived(app, db_url, working_folder_id, expected_revision, true).await
}

#[tauri::command]
pub async fn projects_restore_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
) -> ChatResult<ProjectWorkingFolderRead> {
    set_workspace_archived(app, db_url, working_folder_id, expected_revision, false).await
}

#[tauri::command]
pub async fn projects_open_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let authorized = authorize_working_folder(
        &app,
        &pool,
        &working_folder_id,
        WorkingFolderAuthorizationOperation::FileRead,
    )
    .await?;
    open_authorized_workspace(&authorized)
}

/// Removes an external working folder. The removal cascades into Projects and Chat rows.
#[tauri::command]
pub async fn projects_remove_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    let pool = chat_pool(app.clone(), db_url).await?;
    project_guard::require_folder(&pool, working_folder_id.as_str())
        .await
        .map_err(guard_refusal)?;
    app.state::<crate::chat::terminal::ChatTerminalRegistry>()
        .shutdown_workspace(&working_folder_id)?;
    repository::remove_external_working_folder(&pool, &working_folder_id).await?;
    remove_active_device_binding(&app, &working_folder_id)
}

#[tauri::command]
pub async fn projects_recreate_managed_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let workspace = repository::read_workspace(&pool, &working_folder_id).await?;
    if workspace.kind != WorkingFolderKind::Managed {
        return Err(ChatError::validation(
            "workingFolderId",
            "Only managed project working folders can be recreated",
        ));
    }
    remove_active_device_binding(&app, &working_folder_id)?;
    ensure_managed_working_folder_binding(&app, &pool, &workspace).await?;
    read_workspace(&app, workspace)
}

#[tauri::command]
pub async fn projects_remember_working_folder(
    app: tauri::AppHandle,
    db_url: String,
    project_id: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<()> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let folder = repository::read_workspace(&pool, &working_folder_id).await?;
    if folder.project_id != project_id || folder.archived_at.is_some() {
        return Err(ChatError::validation(
            "workingFolderId",
            "The selected working folder is not active in this project",
        ));
    }
    update_active_working_folder_scope(&app, |scope| {
        scope
            .last_selected_by_project
            .insert(project_id, working_folder_id);
        Ok(())
    })
    .map_err(device_state_error)
}

#[tauri::command]
pub fn projects_last_working_folder(
    app: tauri::AppHandle,
    project_id: String,
) -> ChatResult<Option<ProjectWorkingFolderId>> {
    if project_id.trim().is_empty() || project_id.chars().any(char::is_control) {
        return Err(ChatError::validation("projectId", "project ID is invalid"));
    }
    Ok(read_active_working_folder_scope(&app)
        .map_err(device_state_error)?
        .last_selected_by_project
        .get(&project_id)
        .cloned())
}

/// Refuses archiving a managed working folder. Restoring stays allowed for every kind, so a
/// managed folder archived by an older replica can still be recovered.
fn validate_archive_change(kind: WorkingFolderKind, archived: bool) -> ChatResult<()> {
    if archived && kind == WorkingFolderKind::Managed {
        return Err(ChatError::validation(
            "workingFolderId",
            "Managed project working folders cannot be archived",
        ));
    }
    Ok(())
}

async fn set_workspace_archived(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    expected_revision: u64,
    archived: bool,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let existing = repository::read_workspace(&pool, &working_folder_id).await?;
    validate_archive_change(existing.kind, archived)?;
    project_guard::require_folder(&pool, working_folder_id.as_str())
        .await
        .map_err(guard_refusal)?;
    let workspace = repository::set_workspace_archived(
        &pool,
        &working_folder_id,
        archived,
        expected_revision,
        &now_timestamp()?,
    )
    .await?;
    if archived {
        app.state::<crate::chat::terminal::ChatTerminalRegistry>()
            .shutdown_workspace(&working_folder_id)?;
        crate::chat::revocation::revoke_and_stop_active_runs(
            &app,
            &pool,
            ActiveRunSelector::WorkingFolder(&working_folder_id),
            "The working folder was archived",
        )
        .await?;
    }
    read_workspace(&app, workspace)
}

async fn pick_and_bind_workspace(
    app: &tauri::AppHandle,
    db_url: &str,
    working_folder_id: &ProjectWorkingFolderId,
    title: &str,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    let pool = chat_pool(app.clone(), db_url.to_string()).await?;
    let workspace = repository::read_workspace(&pool, working_folder_id).await?;
    if workspace.kind == WorkingFolderKind::Managed {
        return Err(ChatError::validation(
            "workingFolderId",
            "Managed project working folders do not use external bindings",
        ));
    }
    let start_directory = workspace_picker_start_directory(app, working_folder_id);
    let Some(selection) = pick_workspace_folder(app, title, start_directory).await? else {
        return Ok(None);
    };
    bind_workspace(app, &pool, workspace, &selection)
        .await
        .map(Some)
}

/// Share binding validation between immediate workflows and explicit settings Save.
async fn bind_workspace(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    workspace: ProjectWorkingFolder,
    selection: &Path,
) -> ChatResult<ProjectWorkingFolderRead> {
    if workspace.kind != WorkingFolderKind::External || workspace.archived_at.is_some() {
        return Err(ChatError::validation(
            "workingFolderId",
            "Only active external folders can be rebound",
        ));
    }
    let working_folder_id = &workspace.id;
    project_guard::require_folder(pool, working_folder_id.as_str())
        .await
        .map_err(guard_refusal)?;
    validate_external_folder_outside_vault(app, selection)?;
    ensure_unique_project_path(
        pool,
        app,
        &workspace.project_id,
        Some(&workspace.id),
        selection,
    )
    .await?;
    app.state::<crate::chat::terminal::ChatTerminalRegistry>()
        .shutdown_workspace(working_folder_id)?;
    let (probe, binding) = prepare_workspace_binding(&workspace, selection)?;
    let workspace = if workspace.repository_kind
        == ganbaru_chat_contracts::models::RepositoryKind::None
        && probe.kind == ganbaru_chat_contracts::models::RepositoryKind::Git
    {
        repository::set_workspace_repository(
            pool,
            working_folder_id,
            probe.kind,
            probe.compatibility_identity.as_deref(),
            &now_timestamp()?,
        )
        .await?
    } else {
        workspace
    };
    if store_active_device_binding(app, &workspace.id, binding)? {
        crate::chat::revocation::revoke_and_stop_active_runs(
            app,
            pool,
            ActiveRunSelector::WorkingFolder(&workspace.id),
            "The working folder was moved to another directory",
        )
        .await?;
    }
    read_workspace(app, workspace)
}

async fn ensure_unique_project_path(
    pool: &SqlitePool,
    app: &tauri::AppHandle,
    project_id: &str,
    except_id: Option<&ProjectWorkingFolderId>,
    selected_path: &Path,
) -> ChatResult<()> {
    let selected = std::fs::canonicalize(selected_path).map_err(|_| {
        ChatError::validation(
            "workingFolderPath",
            "Selected working folder is unavailable",
        )
    })?;
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    let siblings = repository::list_workspaces(pool).await?;
    let duplicate = siblings.iter().any(|candidate| {
        candidate.project_id == project_id
            && except_id != Some(&candidate.id)
            && scope.bindings.get(&candidate.id).is_some_and(|binding| {
                std::fs::canonicalize(&binding.canonical_path).is_ok_and(|bound| bound == selected)
            })
    });
    if duplicate {
        return Err(ChatError::new(
            ChatErrorCode::Conflict,
            "This folder is already assigned to the selected project",
            true,
        ));
    }
    Ok(())
}

async fn pick_workspace_folder(
    app: &tauri::AppHandle,
    title: &str,
    start_directory: Option<PathBuf>,
) -> ChatResult<Option<PathBuf>> {
    let title = title.trim();
    if title.is_empty() || title.len() > 160 || title.chars().any(char::is_control) {
        return Err(ChatError::validation(
            "title",
            "Working-folder picker title is invalid",
        ));
    }
    let Some(claim) = crate::native_dialogs::claim_file_dialog() else {
        return Ok(None);
    };
    let (sender, mut receiver) = tauri::async_runtime::channel(1);
    let mut picker = app.dialog().file().set_title(title);
    if let Some(directory) = start_directory {
        picker = picker.set_directory(directory);
    }
    picker.pick_folder(move |selection| {
        drop(claim);
        let result = selection.map(dialog_path).transpose();
        let _ = sender.try_send(result);
    });
    receiver
        .recv()
        .await
        .ok_or_else(|| {
            ChatError::new(
                ChatErrorCode::Internal,
                "Folder picker closed without a result",
                true,
            )
        })?
        .map_err(|_| {
            ChatError::validation(
                "workingFolderPath",
                "Selected project working folder is not a local folder",
            )
        })
}

fn workspace_picker_start_directory(
    app: &tauri::AppHandle,
    working_folder_id: &ProjectWorkingFolderId,
) -> Option<PathBuf> {
    let bound_path = read_active_working_folder_scope(app)
        .ok()
        .and_then(|scope| scope.bindings.get(working_folder_id).cloned())
        .map(|binding| PathBuf::from(binding.canonical_path));
    preferred_workspace_picker_directory(
        bound_path.as_deref(),
        app.path().document_dir().ok().as_deref(),
    )
}

fn preferred_workspace_picker_directory(
    bound_path: Option<&Path>,
    documents_path: Option<&Path>,
) -> Option<PathBuf> {
    bound_path
        .and_then(|path| path.ancestors().find(|candidate| candidate.is_dir()))
        .or_else(|| documents_path.filter(|path| path.is_dir()))
        .map(Path::to_path_buf)
}

fn read_workspace(
    app: &tauri::AppHandle,
    workspace: super::ProjectWorkingFolder,
) -> ChatResult<ProjectWorkingFolderRead> {
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    workspace_read(workspace, &scope)
}

/// Localized text for the native trust dialog. The folder path and the
/// configuration digests are always resolved natively, never by the webview.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkingFolderTrustPrompt {
    pub title: String,
    pub message: String,
    pub trust_label: String,
    pub untrusted_label: String,
    pub cancel_label: String,
}

/// The user's answer to the native trust dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TrustAnswer {
    Trust,
    Untrusted,
    Cancel,
}

/// Records this device's trust decision for a folder's repository programs,
/// hooks, and provider configuration. A folder that defines none of them is
/// trusted without asking, and a trusted record that still matches returns
/// without asking again. Returns `None` when the user cancels the dialog, which
/// leaves the previous decision in place.
#[tauri::command]
pub async fn projects_decide_working_folder_trust(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
    prompt: WorkingFolderTrustPrompt,
) -> ChatResult<Option<ProjectWorkingFolderRead>> {
    validate_trust_prompt(&prompt)?;
    let pool = chat_pool(app.clone(), db_url).await?;
    let (workspace, authorized) = authorize_for_trust(&app, &pool, &working_folder_id).await?;
    let configuration = folder_configuration(authorized.canonical_path.clone()).await?;
    let scope = read_active_working_folder_scope(&app).map_err(device_state_error)?;
    let current = trust_record(&configuration, true, now_timestamp()?);
    let already_trusted = scope.trust.get(&working_folder_id).is_some_and(|record| {
        record.trusted
            && record.git_configuration_digest == current.git_configuration_digest
            && record.provider_configuration_digest == current.provider_configuration_digest
    });
    if !already_trusted {
        let trusted = if configuration.git_is_empty && configuration.provider_is_empty {
            true
        } else {
            match ask_trust(&app, &prompt, &authorized.canonical_path).await? {
                TrustAnswer::Trust => true,
                TrustAnswer::Untrusted => false,
                TrustAnswer::Cancel => return Ok(None),
            }
        };
        store_trust_record(
            &app,
            &working_folder_id,
            trust_record(&configuration, trusted, now_timestamp()?),
        )?;
    }
    read_workspace(&app, workspace).map(Some)
}

/// Revokes trust for a folder on this device. User Git actions then run
/// without repository programs or hooks until the user trusts it again.
#[tauri::command]
pub async fn projects_revoke_working_folder_trust(
    app: tauri::AppHandle,
    db_url: String,
    working_folder_id: ProjectWorkingFolderId,
) -> ChatResult<ProjectWorkingFolderRead> {
    let pool = chat_pool(app.clone(), db_url).await?;
    let (workspace, authorized) = authorize_for_trust(&app, &pool, &working_folder_id).await?;
    let configuration = folder_configuration(authorized.canonical_path.clone()).await?;
    store_trust_record(
        &app,
        &working_folder_id,
        trust_record(&configuration, false, now_timestamp()?),
    )?;
    read_workspace(&app, workspace)
}

async fn authorize_for_trust(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    working_folder_id: &ProjectWorkingFolderId,
) -> ChatResult<(ProjectWorkingFolder, AuthorizedWorkingFolder)> {
    let workspace = repository::read_workspace(pool, working_folder_id).await?;
    let workspace = reconcile_working_folder_binding(app, pool, workspace).await?;
    let scope = read_active_working_folder_scope(app).map_err(device_state_error)?;
    let authorized =
        authorize_workspace(&workspace, &scope, WorkingFolderAuthorizationOperation::Git)?;
    Ok((workspace, authorized))
}

fn validate_trust_prompt(prompt: &WorkingFolderTrustPrompt) -> ChatResult<()> {
    let fields = [
        ("title", prompt.title.as_str(), 160),
        ("message", prompt.message.as_str(), 2_000),
        ("trustLabel", prompt.trust_label.as_str(), 80),
        ("untrustedLabel", prompt.untrusted_label.as_str(), 80),
        ("cancelLabel", prompt.cancel_label.as_str(), 80),
    ];
    for (field, value, limit) in fields {
        let text = value.trim();
        let invalid_character = text
            .chars()
            .any(|character| character.is_control() && character != '\n');
        if text.is_empty() || text.len() > limit || invalid_character {
            return Err(ChatError::validation(field, "Trust prompt text is invalid"));
        }
    }
    let labels = [
        prompt.trust_label.trim(),
        prompt.untrusted_label.trim(),
        prompt.cancel_label.trim(),
    ];
    if labels[0] == labels[1] || labels[0] == labels[2] || labels[1] == labels[2] {
        return Err(ChatError::validation(
            "trustLabel",
            "Trust prompt buttons need distinct labels",
        ));
    }
    Ok(())
}

async fn ask_trust(
    app: &tauri::AppHandle,
    prompt: &WorkingFolderTrustPrompt,
    folder: &Path,
) -> ChatResult<TrustAnswer> {
    let trust_label = prompt.trust_label.trim().to_string();
    let untrusted_label = prompt.untrusted_label.trim().to_string();
    let (sender, mut receiver) = tauri::async_runtime::channel(1);
    app.dialog()
        .message(format!(
            "{}\n\n{}",
            prompt.message.trim(),
            folder.to_string_lossy()
        ))
        .title(prompt.title.trim())
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            trust_label.clone(),
            untrusted_label.clone(),
            prompt.cancel_label.trim().to_string(),
        ))
        .show_with_result(move |result| {
            let _ = sender.try_send(trust_answer(&result, &trust_label, &untrusted_label));
        });
    receiver.recv().await.ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::Internal,
            "Trust dialog closed without a result",
            true,
        )
    })
}

/// Maps a dialog result to an answer. Platforms report custom buttons either
/// by label or as yes and no; anything else, including closing the dialog,
/// cancels.
fn trust_answer(
    result: &MessageDialogResult,
    trust_label: &str,
    untrusted_label: &str,
) -> TrustAnswer {
    match result {
        MessageDialogResult::Yes => TrustAnswer::Trust,
        MessageDialogResult::No => TrustAnswer::Untrusted,
        MessageDialogResult::Custom(label) if label == trust_label => TrustAnswer::Trust,
        MessageDialogResult::Custom(label) if label == untrusted_label => TrustAnswer::Untrusted,
        _ => TrustAnswer::Cancel,
    }
}

async fn chat_pool(app: tauri::AppHandle, db_url: String) -> ChatResult<SqlitePool> {
    db::connect_sqlite(app, db_url)
        .await
        .map_err(|_| ChatError::new(ChatErrorCode::Persistence, "open Chat database", true))
}

fn now_timestamp() -> ChatResult<UtcTimestamp> {
    let now: chrono::DateTime<Utc> = std::time::SystemTime::now().into();
    UtcTimestamp::new(now.to_rfc3339_opts(SecondsFormat::Millis, true))
        .map_err(|_| ChatError::new(ChatErrorCode::Internal, "create Chat timestamp", false))
}

fn dialog_path(path: FilePath) -> Result<PathBuf, String> {
    path.into_path()
        .map_err(|_| "selected path is not local".to_string())
}

fn device_state_error(_error: String) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Project working-folder device state could not be read",
        true,
    )
}

/// A shared project guard refusal, or a failure to read the project's sharing state.
fn guard_refusal(error: String) -> ChatError {
    if error.starts_with("Projects refused") {
        ChatError::new(ChatErrorCode::Permission, error, false)
    } else {
        ChatError::new(ChatErrorCode::Persistence, error, true)
    }
}

#[cfg(test)]
mod tests;
