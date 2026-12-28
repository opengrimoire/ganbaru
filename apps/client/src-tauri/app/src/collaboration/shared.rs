//! The shared roots this vault holds, in one read, for the interface's indicators: the shared
//! badge on rows, "Shared with me" in the sidebars, and the capability guard.
//!
//! The read lists every root bound to an open shared space, whether this person shares it or
//! joined it, with the person's own standing and how many other people hold access. It runs on
//! every platform: it only reads the vault.

use super::CollaborationError;
use super::commands::capability_names;
use super::scoped::{own_person, space_authorization};
use ganbaru_collaboration::{GrantSource, MemberStatus, members_of_space};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{ScopeKind, Server, SpaceId};
use ganbaru_sync_replica::relay::relay_for_sharing;
use serde::Serialize;
use sqlx::{Row, SqlitePool};
use tauri::{AppHandle, Runtime};

/// One shared root as the indicators show it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedScopeView {
    kind: &'static str,
    root_key: String,
    /// `pending` while the root waits to be bound to its space, `shared` once bound.
    sharing: &'static str,
    /// Whether this person owns the space. False while pending.
    is_owner: bool,
    /// This person's standing in the space: `active`, `expired`, `removed`, or `pending`;
    /// `None` while the root is pending or when the space does not record the person.
    own_status: Option<&'static str>,
    /// The capabilities this person holds now, empty unless active.
    own_capabilities: Vec<&'static str>,
    /// How many people other than this person hold active access.
    other_people: u32,
    /// The root's title as this vault holds it, `None` when it is empty, not held, or the root
    /// is a conversation.
    title: Option<String>,
    /// Whether this device keeps a shell for the root because it lacks the project above it.
    held_without_parent: bool,
    /// The ancestor title the space's managers chose to show above a root held without its
    /// project, `None` when they show nothing.
    context_title: Option<String>,
}

fn status_name(status: MemberStatus) -> &'static str {
    match status {
        MemberStatus::Active => "active",
        MemberStatus::Expired => "expired",
        MemberStatus::Removed => "removed",
        MemberStatus::Pending => "pending",
    }
}

/// The roots bound to an open shared space, ordered by kind and key. A space whose log is closed
/// is left out.
async fn shared_roots(
    pool: &SqlitePool,
) -> Result<Vec<(ScopeKind, String, SpaceId, bool)>, String> {
    let rows = sqlx::query(
        "SELECT scopes.scope_kind, scopes.root_key, scopes.space_id, scopes.state
         FROM sync_scopes AS scopes
         JOIN sync_spaces AS spaces ON spaces.space_id = scopes.space_id
         WHERE spaces.kind = 'shared' AND spaces.state = 'active'
           AND NOT EXISTS (SELECT 1 FROM sync_space_closures AS closures
                           WHERE closures.space_id = spaces.space_id)
         ORDER BY scopes.scope_kind, scopes.root_key",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the shared roots: {error}"))?;
    let mut roots = Vec::with_capacity(rows.len());
    for row in rows {
        let kind = ScopeKind::from_name(&row.get::<String, _>("scope_kind"))
            .ok_or_else(|| "a shared root has an unknown kind".to_string())?;
        let space = SpaceId::from_slice(&row.get::<Vec<u8>, _>("space_id"))
            .ok_or_else(|| "a shared root has a malformed space id".to_string())?;
        let active = row.get::<String, _>("state") == "active";
        roots.push((kind, row.get("root_key"), space, active));
    }
    Ok(roots)
}

/// The shell of `root_key`, as whether one exists and the ancestor title it shows.
async fn shell_context(
    pool: &SqlitePool,
    root_key: &str,
) -> Result<(bool, Option<String>), String> {
    let row: Option<Option<String>> =
        sqlx::query_scalar("SELECT context_title FROM collaboration_shells WHERE root_id = ?")
            .bind(root_key)
            .fetch_optional(pool)
            .await
            .map_err(|error| format!("read a shell: {error}"))?;
    Ok(match row {
        Some(title) => (true, title.filter(|title| !title.trim().is_empty())),
        None => (false, None),
    })
}

/// Every shared root this vault holds, with `own`'s standing in each.
pub(super) async fn shared_scopes(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<Vec<SharedScopeView>, CollaborationError> {
    let roots = shared_roots(pool)
        .await
        .map_err(CollaborationError::Failed)?;
    let mut views = Vec::with_capacity(roots.len());
    for (kind, root_key, space, active) in roots {
        let members = if active {
            members_of_space(pool, &space, now_ms)
                .await
                .map_err(|error| CollaborationError::Failed(error.to_string()))?
        } else {
            Vec::new()
        };
        let mine = members.iter().find(|member| member.person == *own);
        let other_people = members
            .iter()
            .filter(|member| member.person != *own && member.status == MemberStatus::Active)
            .count();
        let title = ganbaru_collaboration::space_title(pool, &space)
            .await
            .map_err(|error| CollaborationError::Failed(error.to_string()))?;
        let (held_without_parent, context_title) = shell_context(pool, &root_key)
            .await
            .map_err(CollaborationError::Failed)?;
        views.push(SharedScopeView {
            kind: kind.as_str(),
            root_key,
            sharing: if active { "shared" } else { "pending" },
            is_owner: mine.is_some_and(|member| member.source == GrantSource::Owner),
            own_status: mine.map(|member| status_name(member.status)),
            own_capabilities: mine
                .map(|member| capability_names(member.capabilities))
                .unwrap_or_default(),
            other_people: u32::try_from(other_people).unwrap_or(u32::MAX),
            title,
            held_without_parent,
            context_title,
        });
    }
    Ok(views)
}

/// The shared roots this vault holds, for the shared badges, "Shared with me", and the
/// capability guard. Without a person identity no root can be shared, so the list is empty.
#[tauri::command]
pub async fn collaboration_shared_scopes<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<SharedScopeView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let own = match own_person(&app, &pool).await {
        Ok((own, _)) => own,
        Err(CollaborationError::KeyUnavailable(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    shared_scopes(&pool, &own, crate::vault::now_utc().timestamp_millis()).await
}

/// A shared root that other people reach through the server of this vault.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeliveredScopeView {
    kind: &'static str,
    root_key: String,
    /// The root's title, `None` when it is empty, not held, or the root is a conversation.
    title: Option<String>,
}

/// Whether a space that names `named` delivers through `own`. A server keeps its certificate when
/// its address changes, so the certificate decides.
fn delivers_through(named: Option<&Server>, own: &Server) -> bool {
    named.is_some_and(|named| named.certificate_fingerprint == own.certificate_fingerprint)
}

/// The shared roots whose space names the server the vault `vault_id` delivers through.
async fn delivered_scopes(
    pool: &SqlitePool,
    vault_id: &str,
) -> Result<Vec<DeliveredScopeView>, CollaborationError> {
    let own = match space_authorization(pool, vault_id, SpaceId::personal(vault_id)).await {
        Ok((personal, _)) => relay_for_sharing(&personal),
        Err(CollaborationError::NotShared(_)) => None,
        Err(error) => return Err(error),
    };
    let Some(own) = own else {
        return Ok(Vec::new());
    };
    let roots = shared_roots(pool)
        .await
        .map_err(CollaborationError::Failed)?;
    let mut views = Vec::new();
    for (kind, root_key, space, _) in roots {
        match space_authorization(pool, vault_id, space).await {
            Ok((log, _)) if delivers_through(log.server.as_ref(), &own) => {
                let title = ganbaru_collaboration::space_title(pool, &space)
                    .await
                    .map_err(|error| CollaborationError::Failed(error.to_string()))?;
                views.push(DeliveredScopeView {
                    kind: kind.as_str(),
                    root_key,
                    title,
                });
            }
            Ok(_) | Err(CollaborationError::NotShared(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(views)
}

/// The shared roots that stop reaching people elsewhere when the vault's server stops delivering.
#[tauri::command]
pub async fn collaboration_delivered_scopes<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<DeliveredScopeView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    let vault_id = crate::vault::active_vault_id(&app)?;
    delivered_scopes(&pool, &vault_id).await
}

#[cfg(test)]
mod tests;
