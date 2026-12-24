//! Device-local private scratch targets for organizational assignments.

pub(crate) mod commands;

use super::device_state::{read_active_device_scope, update_active_device_scope};
use super::workspace::AuthorizedWorkingFolder;
use crate::vault;
use ganbaru_chat::coordination::access::{effective_access_level_sql, exceeds_access};
use ganbaru_chat_contracts::models::{
    ChatAgentAccess, ChatError, ChatErrorCode, ChatFolderCapability, ChatResult,
    ChatRuntimeApprovalPolicy, ChatThreadId, ProjectWorkingFolderId, RepositoryKind,
};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Manager;

const SCRATCH_DIRECTORY: &str = "chat-scratch";
const CONVERSATION_RUNTIME_DIRECTORY: &str = "chat-conversation-runtime";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BoundedScratchSize {
    pub(crate) bytes: u64,
    pub(crate) entries: u64,
    pub(crate) truncated: bool,
}

/// Authorizes a neutral, application-managed provider workspace for a
/// conversation assignment that has no organizational execution target.
pub(crate) fn authorize_conversation_runtime(
    app: &tauri::AppHandle,
    thread_id: &ChatThreadId,
) -> ChatResult<AuthorizedWorkingFolder> {
    let runtime_root = managed_path(app, CONVERSATION_RUNTIME_DIRECTORY, thread_id.as_str())?;
    let local_root = app
        .path()
        .app_local_data_dir()
        .map_err(device_state_error)?;
    prepare_managed_directory(&local_root, CONVERSATION_RUNTIME_DIRECTORY, &runtime_root)?;
    let synthetic_id = ProjectWorkingFolderId::new(format!(
        "conversation-runtime:{}",
        hex_digest(thread_id.as_str(), 32)
    ))
    .map_err(|_| scratch_unavailable_error())?;
    Ok(AuthorizedWorkingFolder {
        working_folder_id: synthetic_id,
        canonical_path: runtime_root,
        repository_kind: RepositoryKind::None,
        repository_identity: None,
        repository_storage_identity: None,
        git_trust: ganbaru_chat::git::hardened::GitFolderTrust::Untrusted,
        project_configuration:
            ganbaru_chat_contracts::models::ProjectConfigurationAccess::Restricted,
    })
}

pub(crate) async fn authorize_scratch_target(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    scratch_generation_id: &str,
    execution_environment_id: &str,
) -> ChatResult<AuthorizedWorkingFolder> {
    require_active_scratch_target(pool, scratch_generation_id, execution_environment_id).await?;

    let expected = scratch_path(app, scratch_generation_id)?;
    let paths = read_active_device_scope(app)
        .map_err(device_state_error)?
        .execution_environment_paths;
    let path = match paths.get(execution_environment_id) {
        Some(stored) => validate_stored_scratch_path(&expected, stored)?,
        None => {
            prepare_scratch_directory(app, &expected)?;
            let text = expected
                .to_str()
                .ok_or_else(scratch_unavailable_error)?
                .to_string();
            update_active_device_scope(app, |scope| {
                scope
                    .execution_environment_paths
                    .insert(execution_environment_id.to_string(), text);
                Ok(())
            })
            .map_err(device_state_error)?;
            expected
        }
    };
    let synthetic_id = ProjectWorkingFolderId::new(format!(
        "scratch-target:{}",
        hex_digest(scratch_generation_id, 32)
    ))
    .map_err(|_| scratch_unavailable_error())?;
    Ok(AuthorizedWorkingFolder {
        working_folder_id: synthetic_id,
        canonical_path: path,
        repository_kind: RepositoryKind::None,
        repository_identity: None,
        repository_storage_identity: None,
        git_trust: ganbaru_chat::git::hardened::GitFolderTrust::Untrusted,
        project_configuration:
            ganbaru_chat_contracts::models::ProjectConfigurationAccess::Restricted,
    })
}

pub(crate) async fn resolve_managed_scratch_path_for_inspection(
    app: &tauri::AppHandle,
    pool: &SqlitePool,
    scratch_generation_id: &str,
    execution_environment_id: &str,
) -> ChatResult<PathBuf> {
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1
           FROM chat_scratch_generations generation
           JOIN chat_execution_environments environment
             ON environment.scratch_generation_id = generation.id
            AND environment.kind = 'scratch'
            AND environment.archived_at IS NULL
           WHERE generation.id = ?
             AND environment.id = ?
             AND generation.lifecycle_state IN ('active', 'quarantined', 'cleanup_failed')
             AND generation.removed_at IS NULL
             AND environment.lifecycle_state IN ('available', 'missing', 'cleanup_failed')
         )",
    )
    .bind(scratch_generation_id)
    .bind(execution_environment_id)
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    if !valid {
        return Err(scratch_unavailable_error());
    }
    let expected = scratch_path(app, scratch_generation_id)?;
    let paths = read_active_device_scope(app)
        .map_err(device_state_error)?
        .execution_environment_paths;
    let stored = paths
        .get(execution_environment_id)
        .ok_or_else(scratch_unavailable_error)?;
    validate_stored_scratch_path(&expected, stored)
}

pub(crate) fn bounded_scratch_size(
    root: &Path,
    maximum_entries: u64,
    maximum_bytes: u64,
) -> ChatResult<BoundedScratchSize> {
    ensure_plain_directory(root)?;
    let mut pending = vec![root.to_path_buf()];
    let mut entries = 0_u64;
    let mut bytes = 0_u64;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(io_error)?;
            if metadata.file_type().is_symlink() || metadata_is_reparse_point(&metadata) {
                return Err(scratch_unavailable_error());
            }
            entries = entries.saturating_add(1);
            if entries > maximum_entries {
                return Ok(BoundedScratchSize {
                    bytes,
                    entries: maximum_entries,
                    truncated: true,
                });
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                bytes = bytes.saturating_add(metadata.len());
                if bytes > maximum_bytes {
                    return Ok(BoundedScratchSize {
                        bytes: maximum_bytes,
                        entries,
                        truncated: true,
                    });
                }
            } else {
                return Err(scratch_unavailable_error());
            }
        }
    }
    Ok(BoundedScratchSize {
        bytes,
        entries,
        truncated: false,
    })
}

/// Removes a scratch generation and reports the bytes its regular files held.
///
/// A provider process can still be running inside the generation, so removal goes through
/// `fs::remove_dir_all`, which walks relative to open directory handles and removes links
/// without following them. The byte count is informational and never directs a deletion.
pub(crate) fn remove_managed_scratch_generation(root: &Path) -> ChatResult<u64> {
    ensure_plain_directory(root)?;
    let bytes = regular_file_bytes(root);
    fs::remove_dir_all(root).map_err(io_error)?;
    Ok(bytes)
}

/// Removes the directory of a scratch generation whose rows are gone, and the device paths that
/// name it.
pub(super) fn remove_deleted_generation(
    app: &tauri::AppHandle,
    scratch_generation_id: &str,
) -> ChatResult<()> {
    let path = scratch_path(app, scratch_generation_id)?;
    remove_managed_directory(&path)?;
    let scope = read_active_device_scope(app).map_err(device_state_error)?;
    let names_path = |stored: &str| Path::new(stored) == path;
    if scope
        .execution_environment_paths
        .values()
        .any(|stored| names_path(stored))
    {
        update_active_device_scope(app, |scope| {
            scope
                .execution_environment_paths
                .retain(|_, stored| !names_path(stored));
            Ok(())
        })
        .map_err(device_state_error)?;
    }
    Ok(())
}

/// Removes the managed runtime directory of a deleted conversation thread.
pub(super) fn remove_conversation_runtime(
    app: &tauri::AppHandle,
    thread_id: &ChatThreadId,
) -> ChatResult<()> {
    remove_managed_directory(&managed_path(
        app,
        CONVERSATION_RUNTIME_DIRECTORY,
        thread_id.as_str(),
    )?)
}

/// Removes a managed directory, which may already be gone.
fn remove_managed_directory(path: &Path) -> ChatResult<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(error)),
        Ok(_) => remove_managed_scratch_generation(path).map(|_| ()),
    }
}

/// Bounds the entries visited while reporting removed bytes, far above a realistic scratch tree.
const MAX_REMOVED_BYTES_ENTRIES: u64 = 1_000_000;

fn regular_file_bytes(root: &Path) -> u64 {
    let mut pending = vec![root.to_path_buf()];
    let mut entries_seen = 0_u64;
    let mut bytes = 0_u64;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            entries_seen = entries_seen.saturating_add(1);
            if entries_seen > MAX_REMOVED_BYTES_ENTRIES {
                return bytes;
            }
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if metadata.file_type().is_symlink() || metadata_is_reparse_point(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                bytes = bytes.saturating_add(metadata.len());
            }
        }
    }
    bytes
}

pub(crate) async fn require_reusable_generation(
    pool: &SqlitePool,
    scratch_generation_id: &str,
    authorization_revision_id: &str,
) -> ChatResult<()> {
    let authorization = sqlx::query(
        "SELECT authorization.destination_conversation_id,
                authorization.requester_participant_id,
                authorization.resolved_runtime_approval_policy,
                assignment.agent_id
         FROM chat_scratch_generations generation
         JOIN chat_scratch_scopes scope ON scope.id = generation.scratch_scope_id
         JOIN chat_agent_runs run ON run.scratch_generation_id = generation.id
         JOIN chat_work_assignments assignment ON assignment.id = run.assignment_id
         JOIN chat_assignment_authorization_revisions authorization
           ON authorization.id = run.authorization_revision_id
          AND authorization.assignment_id = run.assignment_id
          AND authorization.scope_digest = run.authorization_scope_digest
         WHERE generation.id = ?
           AND run.authorization_revision_id = ?
           AND generation.lifecycle_state = 'active'
           AND generation.removed_at IS NULL
           AND scope.lifecycle_state IN ('active', 'archived')
           AND scope.removed_at IS NULL
           AND authorization.decision_state = 'allowed'
           AND authorization.revoked_at IS NULL",
    )
    .bind(scratch_generation_id)
    .bind(authorization_revision_id)
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scratch_authority_unavailable_error)?;
    let destination_conversation_id: String = authorization
        .try_get("destination_conversation_id")
        .map_err(persistence_error)?;
    let requester_participant_id: String = authorization
        .try_get("requester_participant_id")
        .map_err(persistence_error)?;
    let agent_id: String = authorization
        .try_get("agent_id")
        .map_err(persistence_error)?;
    let authorized_policy: String = authorization
        .try_get("resolved_runtime_approval_policy")
        .map_err(persistence_error)?;
    if generation_constraints_hold(
        pool,
        scratch_generation_id,
        &destination_conversation_id,
        &agent_id,
        &requester_participant_id,
        Some(&authorized_policy),
    )
    .await?
    {
        Ok(())
    } else {
        Err(scratch_authority_unavailable_error())
    }
}

/// See [`generation_constraints_hold_in_connection`].
pub(crate) async fn generation_constraints_hold(
    pool: &SqlitePool,
    scratch_generation_id: &str,
    destination_conversation_id: &str,
    agent_id: &str,
    requester_participant_id: &str,
    authorized_policy: Option<&str>,
) -> ChatResult<bool> {
    let mut connection = pool.acquire().await.map_err(persistence_error)?;
    generation_constraints_hold_in_connection(
        &mut connection,
        scratch_generation_id,
        destination_conversation_id,
        agent_id,
        requester_participant_id,
        authorized_policy,
    )
    .await
}

/// Returns whether the agent may still run with `authorized_policy`, the runtime approval a
/// scratch authorization froze: it is not archived, it is still in the destination channel, and
/// the channel's current access level still allows scratch work with that approval, as a folder
/// source's live check requires for folder work.
async fn policy_still_covers(
    connection: &mut SqliteConnection,
    destination_conversation_id: &str,
    agent_id: &str,
    authorized_policy: &str,
) -> ChatResult<bool> {
    let approval = match authorized_policy {
        "ask" => ChatRuntimeApprovalPolicy::Ask,
        "auto_approve" => ChatRuntimeApprovalPolicy::AutoApprove,
        _ => return Ok(false),
    };
    let level: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {}
         FROM chat_participants participant
         JOIN chat_agent_channel_memberships access
           ON access.conversation_id = ?
          AND access.agent_id = participant.id
          AND access.removed_at IS NULL
         WHERE participant.id = ? AND participant.archived_at IS NULL",
        effective_access_level_sql("access.conversation_id"),
    )))
    .bind(destination_conversation_id)
    .bind(agent_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(level
        .as_deref()
        .and_then(ChatAgentAccess::parse)
        .is_some_and(|level| !exceeds_access(level, ChatFolderCapability::None, approval, true)))
}

pub(crate) async fn generation_sources_readable_by(
    pool: &SqlitePool,
    scratch_generation_id: &str,
    participant_id: &str,
) -> ChatResult<bool> {
    let mut connection = pool.acquire().await.map_err(persistence_error)?;
    let sources = sqlx::query(
        "SELECT conversation_id
         FROM chat_scratch_generation_sources
         WHERE scratch_generation_id = ?",
    )
    .bind(scratch_generation_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(persistence_error)?;
    for source in sources {
        let conversation_id: String = source
            .try_get("conversation_id")
            .map_err(persistence_error)?;
        if !participant_can_read_source(&mut connection, participant_id, &conversation_id).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Returns whether the scratch generation still belongs to the destination and its retained
/// sources are still readable by everyone who can read the destination.
///
/// `authorized_policy` is the runtime approval frozen by the authorization a run holds. With it,
/// the agent must also still cover that approval, so a scratch run stops at the same point a
/// folder run does. Freezing a new authorization and owner scratch commands hold no frozen
/// approval and pass `None`.
pub(crate) async fn generation_constraints_hold_in_connection(
    connection: &mut SqliteConnection,
    scratch_generation_id: &str,
    destination_conversation_id: &str,
    agent_id: &str,
    requester_participant_id: &str,
    authorized_policy: Option<&str>,
) -> ChatResult<bool> {
    let owns_destination: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1
           FROM chat_scratch_generations generation
           JOIN chat_scratch_scopes scope ON scope.id = generation.scratch_scope_id
           JOIN chat_reply_threads thread ON thread.id = scope.reply_thread_id
           WHERE generation.id = ?
             AND generation.lifecycle_state = 'active'
             AND generation.removed_at IS NULL
             AND scope.agent_id = ?
             AND scope.lifecycle_state IN ('active', 'archived')
             AND scope.removed_at IS NULL
             AND thread.conversation_id = ?
         )",
    )
    .bind(scratch_generation_id)
    .bind(agent_id)
    .bind(destination_conversation_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(persistence_error)?;
    if !owns_destination {
        return Ok(false);
    }
    if let Some(authorized_policy) = authorized_policy
        && !policy_still_covers(
            connection,
            destination_conversation_id,
            agent_id,
            authorized_policy,
        )
        .await?
    {
        return Ok(false);
    }
    let sources = sqlx::query(
        "SELECT conversation_id, audience_revision
         FROM chat_scratch_generation_sources
         WHERE scratch_generation_id = ?",
    )
    .bind(scratch_generation_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(persistence_error)?;
    if sources.is_empty() {
        return Ok(true);
    }
    let current_audience_revision: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM chat_conversation_audience_state WHERE conversation_id = ?",
    )
    .bind(destination_conversation_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_error)?;
    let Some(current_audience_revision) = current_audience_revision else {
        return Ok(false);
    };
    let destination_readers = sqlx::query(
        "SELECT participant.id, participant.participant_kind
         FROM chat_conversation_memberships membership
         JOIN chat_participants participant ON participant.id = membership.participant_id
         LEFT JOIN chat_agent_channel_memberships channel_access
           ON channel_access.conversation_id = membership.conversation_id
          AND channel_access.agent_id = membership.participant_id
          AND channel_access.removed_at IS NULL
         WHERE membership.conversation_id = ?
           AND membership.removed_at IS NULL
           AND (
             participant.participant_kind != 'ai_agent'
             OR channel_access.agent_id IS NOT NULL
           )",
    )
    .bind(destination_conversation_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(persistence_error)?;
    for source in sources {
        let conversation_id: String = source
            .try_get("conversation_id")
            .map_err(persistence_error)?;
        let audience_revision: i64 = source
            .try_get("audience_revision")
            .map_err(persistence_error)?;
        if current_audience_revision < audience_revision
            || !participant_can_read_source(&mut *connection, agent_id, &conversation_id).await?
            || !participant_can_read_source(
                &mut *connection,
                requester_participant_id,
                &conversation_id,
            )
            .await?
        {
            return Ok(false);
        }
        for reader in &destination_readers {
            let participant_id: String = reader.try_get("id").map_err(persistence_error)?;
            if !participant_can_read_source(&mut *connection, &participant_id, &conversation_id)
                .await?
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether `participant_id` is a present member of `conversation_id`, and for an agent also
/// still in the channel, so it reads the channel like any member.
async fn participant_can_read_source(
    connection: &mut SqliteConnection,
    participant_id: &str,
    conversation_id: &str,
) -> ChatResult<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1
           FROM chat_conversation_memberships membership
           JOIN chat_participants participant ON participant.id = membership.participant_id
           LEFT JOIN chat_agent_channel_memberships channel_access
             ON channel_access.conversation_id = membership.conversation_id
            AND channel_access.agent_id = membership.participant_id
            AND channel_access.removed_at IS NULL
           WHERE membership.conversation_id = ?
             AND membership.participant_id = ?
             AND membership.removed_at IS NULL
             AND (
               participant.participant_kind != 'ai_agent'
               OR channel_access.agent_id IS NOT NULL
             )
         )",
    )
    .bind(conversation_id)
    .bind(participant_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(persistence_error)
}

async fn require_active_scratch_target(
    pool: &SqlitePool,
    scratch_generation_id: &str,
    execution_environment_id: &str,
) -> ChatResult<()> {
    let row = sqlx::query(
        "SELECT generation.lifecycle_state AS generation_state,
                environment.lifecycle_state AS environment_state
         FROM chat_scratch_generations generation
         JOIN chat_execution_environments environment
           ON environment.scratch_generation_id = generation.id
          AND environment.kind = 'scratch'
          AND environment.archived_at IS NULL
         WHERE generation.id = ? AND environment.id = ?
           AND generation.removed_at IS NULL",
    )
    .bind(scratch_generation_id)
    .bind(execution_environment_id)
    .fetch_optional(pool)
    .await
    .map_err(persistence_error)?
    .ok_or_else(scratch_unavailable_error)?;
    if row
        .try_get::<String, _>("generation_state")
        .map_err(persistence_error)?
        != "active"
        || row
            .try_get::<String, _>("environment_state")
            .map_err(persistence_error)?
            != "available"
    {
        return Err(scratch_unavailable_error());
    }
    Ok(())
}

fn validate_stored_scratch_path(expected: &Path, stored: &str) -> ChatResult<PathBuf> {
    let stored = PathBuf::from(stored);
    if stored != expected || !managed_directory_is_available(&stored) {
        return Err(scratch_unavailable_error());
    }
    Ok(stored)
}

fn scratch_path(app: &tauri::AppHandle, scratch_generation_id: &str) -> ChatResult<PathBuf> {
    managed_path(app, SCRATCH_DIRECTORY, scratch_generation_id)
}

/// The directory of `id` in the active vault's part of a managed `category`.
fn managed_path(app: &tauri::AppHandle, category: &str, id: &str) -> ChatResult<PathBuf> {
    let local_root = app
        .path()
        .app_local_data_dir()
        .map_err(device_state_error)?;
    let vault_id = vault::active_vault_id(app).map_err(device_state_error)?;
    Ok(local_root
        .join(category)
        .join(hex_digest(&vault_id, 24))
        .join(hex_digest(id, 32)))
}

fn prepare_scratch_directory(app: &tauri::AppHandle, target: &Path) -> ChatResult<()> {
    let local_root = app
        .path()
        .app_local_data_dir()
        .map_err(device_state_error)?;
    prepare_managed_directory(&local_root, SCRATCH_DIRECTORY, target)
}

fn prepare_managed_directory(local_root: &Path, category: &str, target: &Path) -> ChatResult<()> {
    fs::create_dir_all(local_root).map_err(io_error)?;
    ensure_plain_directory(local_root)?;
    let root = local_root.join(category);
    create_plain_directory(&root)?;
    let vault_root = target.parent().ok_or_else(scratch_unavailable_error)?;
    if vault_root.parent() != Some(root.as_path()) {
        return Err(scratch_unavailable_error());
    }
    create_plain_directory(vault_root)?;
    create_plain_directory(target)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(target, fs::Permissions::from_mode(0o700)).map_err(io_error)?;
    }
    Ok(())
}

fn create_plain_directory(path: &Path) -> ChatResult<()> {
    match fs::create_dir(path) {
        Ok(()) => ensure_plain_directory(path),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure_plain_directory(path)
        }
        Err(error) => Err(io_error(error)),
    }
}

fn ensure_plain_directory(path: &Path) -> ChatResult<()> {
    let metadata = fs::symlink_metadata(path).map_err(io_error)?;
    if metadata.file_type().is_symlink()
        || metadata_is_reparse_point(&metadata)
        || !metadata.is_dir()
    {
        return Err(scratch_unavailable_error());
    }
    Ok(())
}

#[cfg(windows)]
fn metadata_is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    metadata.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
        != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn managed_directory_is_available(path: &Path) -> bool {
    ensure_plain_directory(path).is_ok()
}

fn hex_digest(value: &str, length: usize) -> String {
    let digest = format!("{:x}", Sha256::digest(value.as_bytes()));
    digest[..length.min(digest.len())].to_string()
}

fn scratch_unavailable_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::NotFound,
        "Private scratch is unavailable on this device",
        true,
    )
}

fn scratch_authority_unavailable_error() -> ChatError {
    ChatError::new(
        ChatErrorCode::Permission,
        "Private scratch authorization is no longer active",
        false,
    )
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Private scratch state could not be verified",
        true,
    )
}

fn device_state_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Private scratch device state is unavailable",
        true,
    )
}

fn io_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Internal,
        "Private scratch directory could not be prepared",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-09-18T12:00:00.000Z";
    pub(super) const GENERATION: &str = "generation:reuse";
    const AUTHORIZATION: &str = "authorization:reuse";
    pub(super) const AGENT: &str = "participant:scratch-agent";

    /// Returns the default channel conversation of the test project, whose id is derived.
    pub(super) fn destination_conversation() -> String {
        ganbaru_chat::project_defaults::default_channel_ids("project-chat")
            .unwrap()
            .0
    }

    /// Builds a real-schema scratch assignment that froze the `ask` approval.
    pub(super) async fn pool_with_scratch_assignment(scope_owner: &str) -> SqlitePool {
        pool_with_frozen_scratch_assignment(scope_owner, "ask").await
    }

    /// Builds a real-schema scratch assignment that froze the `approval` policy, without
    /// disabling foreign keys or triggers.
    async fn pool_with_frozen_scratch_assignment(scope_owner: &str, approval: &str) -> SqlitePool {
        let pool = crate::chat::tests::repository::pool_with_thread().await;
        let conversation = destination_conversation();
        for (id, name) in [
            (AGENT, "Scratch agent"),
            ("participant:other-agent", "Other agent"),
        ] {
            sqlx::query(
                "INSERT INTO chat_participants
                    (id, participant_kind, display_name, created_at, updated_at)
                 VALUES (?, 'ai_agent', ?, ?, ?)",
            )
            .bind(id)
            .bind(name)
            .bind(NOW)
            .bind(NOW)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO chat_agents
                    (participant_id, provider_family_id, created_at, updated_at)
                 VALUES (?, 'codex', ?, ?)",
            )
            .bind(id)
            .bind(NOW)
            .bind(NOW)
            .execute(&pool)
            .await
            .unwrap();
        }
        let level = if approval == "auto_approve" {
            "own"
        } else {
            "ask"
        };
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO chat_agent_policy_revisions
                (id, agent_id, model_selection_data, created_at)
             VALUES ('policy:scratch', '{AGENT}', '{{}}', '{NOW}');
             UPDATE chat_channels SET agent_access = '{level}'
             WHERE conversation_id = '{conversation}';
             INSERT INTO chat_conversation_memberships
                (conversation_id, participant_id, sync_key, membership_role, created_at,
                 updated_at)
             VALUES ('{conversation}', '{AGENT}', 'membership:scratch', 'member',
                     '{NOW}', '{NOW}');
             INSERT INTO chat_agent_channel_memberships
                (conversation_id, agent_id, sync_key, created_at, updated_at)
             VALUES ('{conversation}', '{AGENT}', 'channel-membership:scratch', '{NOW}', '{NOW}');
             INSERT INTO chat_conversation_items
                (id, conversation_id, item_kind, order_key, created_at)
             VALUES ('item:scratch', '{conversation}', 'message', 'c000', '{NOW}');
             INSERT INTO chat_communication_messages
                (item_id, author_participant_id, created_at)
             VALUES ('item:scratch', 'person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC', '{NOW}');
             INSERT INTO chat_reply_threads
                (id, conversation_id, root_item_id, last_activity_at, created_at, updated_at)
             VALUES ('reply:scratch', '{conversation}', 'item:scratch', '{NOW}', '{NOW}', '{NOW}');
             INSERT INTO chat_work_assignments
                (id, reply_thread_id, agent_id, triggering_message_item_id,
                 model_selection_schema_version, model_selection_data, state, created_at, updated_at)
             VALUES ('assignment:scratch', 'reply:scratch', '{AGENT}', 'item:scratch', 1, json_object('providerManagedModel', json('true')),
                     'working', '{NOW}', '{NOW}');"
        )))
        .execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO chat_scratch_scopes
                (id, reply_thread_id, agent_id, created_at, updated_at)
             VALUES ('scope:scratch', 'reply:scratch', ?, ?, ?)",
        )
        .bind(scope_owner)
        .bind(NOW)
        .bind(NOW)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "INSERT INTO chat_scratch_generations
                (id, scratch_scope_id, generation, created_at, updated_at)
             VALUES ('{GENERATION}', 'scope:scratch', 1, '{NOW}', '{NOW}');
             INSERT INTO chat_execution_environments
                (id, scratch_generation_id, kind, display_name, created_at, updated_at)
             VALUES ('environment:scratch', '{GENERATION}', 'scratch', 'Private scratch', '{NOW}', '{NOW}');
             UPDATE chat_threads SET working_folder_id = NULL,
                 execution_environment_id = 'environment:scratch', scratch_generation_id = '{GENERATION}'
             WHERE id = 'thread-1';
             INSERT INTO chat_assignment_authorization_revisions
                (id, assignment_id, revision, requester_participant_id, destination_conversation_id,
                 execution_environment_id, resolved_runtime_approval_policy, scope_digest,
                 decision_state, created_at)
             VALUES ('{AUTHORIZATION}', 'assignment:scratch', 1, 'person:S7Bvjk46dxXSAdVz0KpCN2LlXavWGiwC', '{conversation}',
                     'environment:scratch', '{approval}', printf('%064d', 0), 'allowed', '{NOW}');
             INSERT INTO chat_turns
                (id, thread_id, ordinal, state, safety_mode, interaction_mode, created_at, updated_at)
             VALUES ('turn:scratch', 'thread-1', 1, 'active', 'ask_for_approval', 'build', '{NOW}', '{NOW}');
             INSERT INTO chat_agent_runs
                (id, assignment_id, project_id, execution_environment_id, scratch_generation_id,
                 authorization_revision_id, authorization_scope_digest,
                 provider_turn_id, provider_thread_id, state, run_ordinal, created_at, updated_at)
             VALUES ('run:scratch', 'assignment:scratch', 'project-chat', 'environment:scratch',
                     '{GENERATION}', '{AUTHORIZATION}', printf('%064d', 0),
                     'turn:scratch', 'thread-1', 'working', 1, '{NOW}', '{NOW}');"
        )))
        .execute(&pool).await.unwrap();
        pool
    }

    async fn retain_destination_source(pool: &SqlitePool) {
        let inserted = sqlx::query(
            "INSERT INTO chat_scratch_generation_sources
                (scratch_generation_id, conversation_id, lower_order_key, lower_item_id,
                 high_order_key, high_item_id, audience_revision, created_at)
             SELECT ?, conversation_id, 'c000', '', 'c000', 'item:scratch', revision, ?
             FROM chat_conversation_audience_state WHERE conversation_id = ?",
        )
        .bind(GENERATION)
        .bind(NOW)
        .bind(destination_conversation())
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(inserted.rows_affected(), 1);
    }

    #[tokio::test]
    async fn scratch_reuse_resolves_the_assignment_agent_and_retained_sources() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();
        retain_destination_source(&pool).await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn scratch_reuse_rejects_a_different_scope_owner() {
        let pool = pool_with_scratch_assignment("participant:other-agent").await;
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }

    #[tokio::test]
    async fn scratch_reuse_rejects_revoked_authorization() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();
        sqlx::query("UPDATE chat_assignment_authorization_revisions SET decision_state = 'revoked', revoked_at = ? WHERE id = ?")
            .bind(NOW).bind(AUTHORIZATION).execute(&pool).await.unwrap();
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }

    /// Sets the destination channel's own agent access, `None` inheriting the project value.
    async fn set_channel_access(pool: &SqlitePool, access: Option<&str>) {
        sqlx::query("UPDATE chat_channels SET agent_access = ? WHERE conversation_id = ?")
            .bind(access)
            .bind(destination_conversation())
            .execute(pool)
            .await
            .unwrap();
    }

    /// Builds a scratch assignment that froze `auto_approve` in a channel at own.
    async fn pool_with_auto_approved_scratch() -> SqlitePool {
        pool_with_frozen_scratch_assignment(AGENT, "auto_approve").await
    }

    #[tokio::test]
    async fn scratch_constraints_fail_after_channel_narrowing() {
        let pool = pool_with_auto_approved_scratch().await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();

        set_channel_access(&pool, Some("ask")).await;
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }

    /// Ask scratch work stays covered at own and ask and stops at read and talk, whichever scope
    /// sets the effective level.
    #[tokio::test]
    async fn scratch_constraints_follow_the_effective_level_at_every_scope() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        for (access, covered) in [
            ("own", true),
            ("ask", true),
            ("read", false),
            ("talk", false),
        ] {
            set_channel_access(&pool, Some(access)).await;
            assert_eq!(
                require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
                    .await
                    .is_ok(),
                covered,
                "a channel at {access}"
            );
        }

        set_channel_access(&pool, None).await;
        sqlx::query(
            "INSERT INTO chat_project_agent_settings
                (project_id, agent_access, created_at, updated_at)
             VALUES ('project-chat', 'read', ?, ?)",
        )
        .bind(NOW)
        .bind(NOW)
        .execute(&pool)
        .await
        .unwrap();
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission, "a project at read");

        sqlx::query("UPDATE chat_project_agent_settings SET agent_access = NULL")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE chat_agent_app_settings SET agent_access = 'ask'")
            .execute(&pool)
            .await
            .unwrap();
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();
        sqlx::query("UPDATE chat_agent_app_settings SET agent_access = 'talk'")
            .execute(&pool)
            .await
            .unwrap();
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission, "the app at talk");
    }

    #[tokio::test]
    async fn scratch_constraints_fail_after_agent_archive() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();

        sqlx::query("UPDATE chat_participants SET archived_at = ? WHERE id = ?")
            .bind(NOW)
            .bind(AGENT)
            .execute(&pool)
            .await
            .unwrap();

        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }

    #[tokio::test]
    async fn scratch_reuse_rejects_unknown_identifiers_and_inactive_generations() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        for (generation, authorization) in [
            ("generation:unknown", AUTHORIZATION),
            (GENERATION, "authorization:unknown"),
        ] {
            let error = require_reusable_generation(&pool, generation, authorization)
                .await
                .unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Permission);
        }
        for state in [
            "quarantined",
            "cleanup_pending",
            "cleanup_failed",
            "removed",
        ] {
            sqlx::query("UPDATE chat_scratch_generations SET lifecycle_state = ? WHERE id = ?")
                .bind(state)
                .bind(GENERATION)
                .execute(&pool)
                .await
                .unwrap();
            let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
                .await
                .unwrap_err();
            assert_eq!(error.code, ChatErrorCode::Permission);
        }
    }

    #[tokio::test]
    async fn scratch_reuse_rechecks_retained_source_access() {
        let pool = pool_with_scratch_assignment(AGENT).await;
        retain_destination_source(&pool).await;
        require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE chat_agent_channel_memberships SET removed_at = '2026-09-18T12:30:00.000Z' WHERE agent_id = ?",
        )
        .bind(AGENT)
        .execute(&pool)
        .await
        .unwrap();
        let error = require_reusable_generation(&pool, GENERATION, AUTHORIZATION)
            .await
            .unwrap_err();
        assert_eq!(error.code, ChatErrorCode::Permission);
    }

    #[test]
    fn scratch_paths_use_only_bounded_digest_segments() {
        assert_eq!(hex_digest("vault/../../outside", 24).len(), 24);
        assert_eq!(hex_digest("generation\\outside", 32).len(), 32);
        assert!(!hex_digest("generation\\outside", 32).contains('/'));
    }

    #[cfg(unix)]
    #[test]
    fn scratch_removal_unlinks_links_without_touching_their_targets() {
        let base = std::env::temp_dir().join(format!(
            "ganbaru-scratch-removal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let outside = base.join("outside");
        let generation = base.join("generation");
        fs::create_dir_all(outside.join("nested")).unwrap();
        fs::write(outside.join("nested/victim"), b"keep").unwrap();
        fs::create_dir_all(generation.join("work")).unwrap();
        fs::write(generation.join("work/output"), b"12345").unwrap();
        std::os::unix::fs::symlink(&outside, generation.join("work/link-to-outside")).unwrap();
        std::os::unix::fs::symlink(outside.join("nested/victim"), generation.join("victim"))
            .unwrap();

        let removed = remove_managed_scratch_generation(&generation).unwrap();

        assert_eq!(removed, 5);
        assert!(!generation.exists());
        assert_eq!(fs::read(outside.join("nested/victim")).unwrap(), b"keep");
        fs::remove_dir_all(&base).unwrap();
    }
}
