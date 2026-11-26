//! The scope context a managing device publishes around a shared root, and the device-local
//! shells a member fills from it.
//!
//! A manager writes the context only from rows it holds: a root or ancestor this device lacks
//! leaves the published context as it is, so a manager on another device never clears what the
//! sharing device wrote. Only a Chat channel shows an ancestor, its project; the other scope
//! kinds show nothing above the root, so they write nothing.

use ganbaru_collaboration::{
    JoinStatus, MemberStatus, ScopeContextAncestor, ScopeContextKind, members_of_space,
    scope_context_of_space, scope_of_space, write_scope_context,
};
use ganbaru_contacts::{PersonPublicKey, validate_display_text};
use ganbaru_projects::icons::{MISSING_ICON_FALLBACK, PROJECT_ICON_REFERENCE_PREFIX};
use ganbaru_projects::shells::{ShellRootKind, fill_shell_from_scope_context, shell_of};
use ganbaru_sync_contracts::bounds::{
    MAX_SCOPE_CONTEXT_COLOR, MAX_SCOPE_CONTEXT_ICON_CHARS, MAX_SCOPE_CONTEXT_TITLE_CHARS,
};
use ganbaru_sync_contracts::{Capabilities, ScopeKind, SpaceId};
use sqlx::SqlitePool;

/// The sync table that holds the scope context, as a pass reports it.
const SCOPE_CONTEXT_TABLE: &str = "collab_scope_context";

/// Writes the scope context of `space` from the rows this device holds, and reports whether a
/// row changed. A space without a bound scope, a root kind with no ancestor to show, and a
/// root or ancestor this device does not hold write nothing.
pub(super) async fn publish_space_context(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<bool, String> {
    let Some((kind, root_key)) = scope_of_space(pool, space)
        .await
        .map_err(|error| format!("read the scope of a space: {error}"))?
    else {
        return Ok(false);
    };
    let Some(ancestors) = ancestors_of(pool, kind, &root_key).await? else {
        return Ok(false);
    };
    let current = scope_context_of_space(pool, space)
        .await
        .map_err(|error| error.to_string())?;
    if current == ancestors {
        return Ok(false);
    }
    write_scope_context(pool, space, &ancestors)
        .await
        .map_err(|error| error.to_string())?;
    Ok(true)
}

/// Refreshes the scope context of every active shared space where `own` holds
/// `manage_space`, so a renamed ancestor follows. A space that fails is logged and the rest
/// still run; the result reports whether any row changed.
pub(super) async fn refresh_scope_context(
    pool: &SqlitePool,
    own: &PersonPublicKey,
    now_ms: i64,
) -> Result<bool, String> {
    let mut changed = false;
    for space in active_shared_spaces(pool).await? {
        let members = members_of_space(pool, &space, now_ms)
            .await
            .map_err(|error| error.to_string())?;
        let manages = members.iter().any(|member| {
            member.person == *own
                && member.status == MemberStatus::Active
                && member.capabilities.grants(Capabilities::MANAGE_SPACE)
        });
        if !manages {
            continue;
        }
        match publish_space_context(pool, &space).await {
            Ok(written) => changed |= written,
            Err(error) => eprintln!("collaboration: scope context of a space: {error}"),
        }
    }
    Ok(changed)
}

/// Fills or refreshes the shell of the root of every space the person joined, when the root
/// kind takes a shell and this device does not hold the root's project. Spaces this device
/// founded have no join record, so they get no shell. A space that fails is logged and the
/// rest still run; the result reports whether a shell changed.
pub(super) async fn fill_member_shells(pool: &SqlitePool) -> Result<bool, String> {
    let records = ganbaru_sync_replica::service::join::load_records(pool).await?;
    let mut roots = Vec::new();
    for record in records.joins.values() {
        if !matches!(record.status, JoinStatus::Joined { .. }) {
            continue;
        }
        match shell_root(pool, &record.space).await {
            Ok(Some((root_key, shell_kind))) => roots.push((root_key, shell_kind, record.space)),
            Ok(None) => {}
            Err(error) => eprintln!("collaboration: shell of a joined space: {error}"),
        }
    }
    if roots.is_empty() {
        return Ok(false);
    }
    // The connection is taken only once the pool reads above are done, so a small pool never
    // waits on itself.
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open a connection for shells: {error}"))?;
    let mut changed = false;
    for (root_key, shell_kind, space) in roots {
        let before = match shell_of(&mut conn, &root_key).await {
            Ok(before) => before,
            Err(error) => {
                eprintln!("collaboration: read the shell of a joined space: {error}");
                continue;
            }
        };
        match fill_shell_from_scope_context(&mut conn, &root_key, shell_kind, &space).await {
            Ok(after) => changed |= before.as_ref() != Some(&after),
            Err(error) => eprintln!("collaboration: fill the shell of a joined space: {error}"),
        }
    }
    Ok(changed)
}

/// The root of a joined space and its shell kind, when the root kind takes a shell and this
/// device does not hold the root's project.
async fn shell_root(
    pool: &SqlitePool,
    space: &SpaceId,
) -> Result<Option<(String, ShellRootKind)>, String> {
    let Some((kind, root_key)) = scope_of_space(pool, space)
        .await
        .map_err(|error| format!("read the scope of a joined space: {error}"))?
    else {
        return Ok(None);
    };
    let Some(shell_kind) = shell_root_kind(kind) else {
        return Ok(None);
    };
    if holds_project_of(pool, shell_kind, &root_key).await? {
        return Ok(None);
    }
    Ok(Some((root_key, shell_kind)))
}

/// Whether a pass that reported `tables` applied scope context rows.
pub(super) fn applied_scope_context(tables: &[String]) -> bool {
    tables.iter().any(|table| table == SCOPE_CONTEXT_TABLE)
}

async fn active_shared_spaces(pool: &SqlitePool) -> Result<Vec<SpaceId>, String> {
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT space_id FROM sync_spaces WHERE kind = 'shared' AND state = 'active'",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read the shared spaces: {error}"))?;
    Ok(rows
        .iter()
        .filter_map(|bytes| SpaceId::from_slice(bytes))
        .collect())
}

/// The shell kind of a root kind, or `None` for a kind a person never holds without its
/// project.
fn shell_root_kind(kind: ScopeKind) -> Option<ShellRootKind> {
    match kind {
        ScopeKind::NotesFolder => Some(ShellRootKind::NotesFolder),
        ScopeKind::NotesPage => Some(ShellRootKind::NotesPage),
        ScopeKind::ChatChannel => Some(ShellRootKind::ChatChannel),
        ScopeKind::Project | ScopeKind::ChatConversation => None,
    }
}

/// Whether this device holds the project the root `root_key` hangs from, so the root sits in
/// its own tree and needs no shell.
async fn holds_project_of(
    pool: &SqlitePool,
    kind: ShellRootKind,
    root_key: &str,
) -> Result<bool, String> {
    let query = match kind {
        ShellRootKind::NotesFolder => {
            "SELECT EXISTS (SELECT 1 FROM notes_folders AS root
                 JOIN projects ON projects.id = root.project_id WHERE root.id = ?)"
        }
        ShellRootKind::NotesPage => {
            "SELECT EXISTS (SELECT 1 FROM notes_pages AS root
                 JOIN projects ON projects.id = root.project_id WHERE root.id = ?)"
        }
        ShellRootKind::ChatChannel => {
            "SELECT EXISTS (SELECT 1 FROM chat_channels AS root
                 JOIN projects ON projects.id = root.project_id WHERE root.id = ?)"
        }
    };
    sqlx::query_scalar::<_, bool>(query)
        .bind(root_key)
        .fetch_one(pool)
        .await
        .map_err(|error| format!("read the project of a shared root: {error}"))
}

/// The ancestors the root shows, nearest first, or `None` when this device cannot say: a root
/// kind with nothing to show, or a root or project row it does not hold.
async fn ancestors_of(
    pool: &SqlitePool,
    kind: ScopeKind,
    root_key: &str,
) -> Result<Option<Vec<ScopeContextAncestor>>, String> {
    if kind != ScopeKind::ChatChannel {
        return Ok(None);
    }
    let project: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT projects.name, projects.icon, projects.color FROM chat_channels
         JOIN projects ON projects.id = chat_channels.project_id
         WHERE chat_channels.id = ?",
    )
    .bind(root_key)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("read the project of a shared channel: {error}"))?;
    Ok(project
        .map(|(name, icon, color)| project_ancestor(&name, &icon, color).into_iter().collect()))
}

/// The project as a context ancestor, held to the context bounds: the title is trimmed and
/// cut to its bound, an icon past its bound or naming a managed icon file (which a member does
/// not hold) is omitted, and a project whose title is not displayable shows nothing.
fn project_ancestor(name: &str, icon: &str, color: i64) -> Option<ScopeContextAncestor> {
    let title: String = name
        .trim()
        .chars()
        .take(MAX_SCOPE_CONTEXT_TITLE_CHARS)
        .collect();
    let title = title.trim_end().to_owned();
    validate_display_text(&title, 4 * MAX_SCOPE_CONTEXT_TITLE_CHARS).ok()?;
    let icon = Some(icon.to_owned()).filter(|icon| {
        !icon.is_empty()
            && icon != MISSING_ICON_FALLBACK
            && !icon.starts_with(PROJECT_ICON_REFERENCE_PREFIX)
            && icon.chars().count() <= MAX_SCOPE_CONTEXT_ICON_CHARS
            && !icon.contains('\0')
    });
    let color = u8::try_from(color)
        .ok()
        .filter(|color| *color <= MAX_SCOPE_CONTEXT_COLOR);
    Some(ScopeContextAncestor {
        kind: ScopeContextKind::Project,
        title,
        icon,
        color,
    })
}

#[cfg(test)]
mod tests;
