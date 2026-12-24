//! Capability checks a Projects command runs before it writes.
//!
//! A row of a shared project changes only when the person's access in that space allows it.
//! The anchor judges every sealed change and the local seal holds a change the person may not
//! make, but the held change would still stay in the local domain rows and leave this device
//! out of step with the space, so these checks refuse the command first.
//!
//! Each change names the table whose write rule it needs, and the capability comes from that
//! rule: `manage_space` for the project, its structure, custom field definitions, shared views,
//! and working folder rows; `edit_tasks` for tasks and what hangs off them. The home is read
//! from the domain rows through the same scope rules the seal uses. A personal row needs
//! nothing, a row of an active space needs the person's active entry with the capability, and a
//! row of a space this device is still binding is let through, as the seal holds its change
//! until the binding finishes and judges it then. A row whose home cannot be confirmed is
//! refused. A value a shared project holds only empty is refused when it changes in any shared
//! space, a binding one included, and so is an external working folder.

use ganbaru_collaboration::{MemberStatus, members_of_space};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_projects::shared_writes::{PersonalValue, PersonalValues, SharedWrite, SharedWrites};
use ganbaru_sync::Engine;
use ganbaru_sync::manifest::vault::projects::{FOLDERS_TABLE, PROJECTS_TABLE, TASKS_TABLE};
use ganbaru_sync::scope::{Home, Resolver};
use ganbaru_sync_contracts::{Capabilities, SpaceId, TableId};
use sqlx::SqlitePool;

// Every refusal starts with `Projects refused (<code>):`, so the interface can recognize it by
// its code; the rest is diagnostic text for logs.
/// Refusal for a person whose access in the space does not allow the change.
pub(crate) const NOT_PERMITTED: &str = "Projects refused (not_permitted): your access to this shared project does not allow the change";
/// Refusal for a row whose space cannot be confirmed.
pub(crate) const UNRESOLVED: &str =
    "Projects refused (unresolved): the space this belongs to could not be confirmed";
/// Refusal for a shared row on a device without the person identity.
pub(crate) const NO_IDENTITY: &str =
    "Projects refused (no_identity): the person identity is not ready";
/// Refusal for a value that stays personal, written into a shared project.
pub(crate) const PERSONAL_VALUE: &str = "Projects refused (personal_value): reminders and Focus playlist, work environment, and blocker choices stay personal in a shared project";
/// Refusal for an external working folder added to a shared project.
#[cfg_attr(mobile, allow(dead_code))]
pub(crate) const EXTERNAL_FOLDER: &str =
    "Projects refused (external_folder): a shared project cannot hold a folder of this device";
/// Refusal for a person without access to the project, or an agent it cannot use.
pub(crate) const NOT_ASSIGNABLE: &str = "Projects refused (not_assignable): only a person with access to this project or an agent it can use can be named";

/// Refuses unless this person may make every change of `request`, and the request sets no
/// value a shared project holds only empty. A request that resends the value the row already
/// holds passes, as an edit form sends every field: the seal empties it in the space, see
/// `ganbaru_sync`'s withheld columns.
pub(crate) async fn require_request<T: SharedWrites>(
    pool: &SqlitePool,
    request: &T,
) -> Result<(), String> {
    if let Some(personal) = request.personal_values()
        && shared_space(pool, personal.table, &personal.key)
            .await?
            .is_some()
        && changes_personal_values(pool, &personal).await?
    {
        return Err(PERSONAL_VALUE.to_string());
    }
    require(pool, &request.shared_writes()).await
}

/// Whether `personal` sets any value other than the one its row holds.
async fn changes_personal_values(
    pool: &SqlitePool,
    personal: &PersonalValues,
) -> Result<bool, String> {
    let manifest = Engine::vault().manifest();
    let table = manifest
        .table(personal.table)
        .ok_or_else(|| UNRESOLVED.to_string())?;
    let withheld = manifest
        .scope(personal.table)
        .and_then(|scope| scope.write)
        .map_or(&[][..], |rule| rule.withheld);
    for (column, value) in &personal.values {
        if !withheld.contains(column) {
            return Err(format!(
                "Projects personal value {column} is not withheld in {}",
                table.name
            ));
        }
        // The table name comes from the manifest and the column from its withheld list, so the
        // query names only static identifiers.
        let query =
            sqlx::AssertSqlSafe(format!("SELECT {column} FROM {} WHERE id = ?", table.name));
        let unchanged = match value {
            PersonalValue::Text(text) => {
                let stored: Option<Option<String>> = sqlx::query_scalar(query)
                    .bind(&personal.key)
                    .fetch_optional(pool)
                    .await
                    .map_err(|error| format!("read Projects personal value: {error}"))?;
                stored.flatten().as_deref() == Some(text.as_str())
            }
            PersonalValue::Integer(number) => {
                let stored: Option<Option<i64>> = sqlx::query_scalar(query)
                    .bind(&personal.key)
                    .fetch_optional(pool)
                    .await
                    .map_err(|error| format!("read Projects personal value: {error}"))?;
                stored.flatten() == Some(*number)
            }
        };
        if !unchanged {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Refuses unless this person may make every change of `writes`.
pub(crate) async fn require(pool: &SqlitePool, writes: &[SharedWrite]) -> Result<(), String> {
    let needs = needs(pool, writes).await?;
    if needs.is_empty() {
        return Ok(());
    }
    let own = own_person(pool).await?;
    check_needs(pool, &needs, own.as_ref(), now_ms()).await
}

/// Refuses unless this person may change row `key` of `table`.
pub(crate) async fn require_row(
    pool: &SqlitePool,
    table: TableId,
    key: &str,
) -> Result<(), String> {
    require(pool, &[SharedWrite::row(table, key)]).await
}

/// Refuses unless this person may write rows of `table` under project `project_id`.
pub(crate) async fn require_in_project(
    pool: &SqlitePool,
    table: TableId,
    project_id: &str,
) -> Result<(), String> {
    require(
        pool,
        &[SharedWrite::under(table, PROJECTS_TABLE, project_id)],
    )
    .await
}

/// Refuses an external working folder for project `project_id` when the project lives in a
/// shared space. The folder it names exists only on this device, so its row stays personal and
/// never reaches the other members, and a shared project keeps to the folder every member has.
#[cfg_attr(mobile, allow(dead_code))]
pub(crate) async fn require_external_folder_allowed(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<(), String> {
    if shared_space(pool, PROJECTS_TABLE, project_id)
        .await?
        .is_some()
    {
        return Err(EXTERNAL_FOLDER.to_string());
    }
    Ok(())
}

/// Refuses unless `participant_id` may be assigned task `task_id`, or review it, which follows
/// the same rule. The participant is a person or a Chat agent.
///
/// A task of a personal project takes only this person. A task of a shared space takes a person
/// whose entry there is active; a space this device is still binding takes only this person, as
/// its members are not known yet. An agent must be on the project's roster and one the project can
/// use, see [`super::task_agents`]. Removing an assignee or a reviewer needs no such check, so a person
/// who left the project or an agent it no longer offers can still be taken off its tasks.
pub(crate) async fn require_assignable(
    pool: &SqlitePool,
    task_id: &str,
    participant_id: &str,
) -> Result<(), String> {
    require_all_assignable(pool, task_id, &[participant_id]).await
}

/// Refuses unless every person or agent in `participant_ids` may be assigned task `task_id`, by
/// the rule of [`require_assignable`]. A person custom field names its new entries this way.
pub(crate) async fn require_all_assignable(
    pool: &SqlitePool,
    task_id: &str,
    participant_ids: &[&str],
) -> Result<(), String> {
    if participant_ids.is_empty() {
        return Ok(());
    }
    let assignable = assignable_participants(pool, TASKS_TABLE, task_id.trim()).await?;
    if participant_ids
        .iter()
        .all(|id| assignable.iter().any(|known| known == id.trim()))
    {
        Ok(())
    } else {
        Err(NOT_ASSIGNABLE.to_string())
    }
}

/// The contact ids of the people and the participant ids of the agents a task under project
/// `project_id` may name, by the rules of [`require_assignable`].
pub(crate) async fn assignable_in_project(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Vec<String>, String> {
    assignable_participants(pool, PROJECTS_TABLE, project_id.trim()).await
}

/// The shared space project `project_id` lives in, a space still binding included, or `None`
/// for a personal project. Refuses a project whose home cannot be confirmed.
pub(crate) async fn project_home(
    pool: &SqlitePool,
    project_id: &str,
) -> Result<Option<SpaceId>, String> {
    shared_space(pool, PROJECTS_TABLE, project_id).await
}

/// The people and agents a task living with row `key` of `table` may name: this person for a
/// personal row or a space still binding, the active members for a shared one, and the agents
/// of [`super::task_agents::candidate_agents`].
async fn assignable_participants(
    pool: &SqlitePool,
    table: TableId,
    key: &str,
) -> Result<Vec<String>, String> {
    let engine = Engine::vault();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Projects assignee check: {error}"))?;
    let home = Resolver::new()
        .resolve_materialized(&engine, &mut conn, table, key)
        .await
        .map_err(|error| format!("resolve Projects space: {error}"))?;
    drop(conn);
    let (mut participants, space) = match home {
        Home::Personal => (own_contact_id(pool).await?, None),
        Home::Pending(space) => (own_contact_id(pool).await?, Some(space)),
        Home::Space(space) => (
            members_of_space(pool, &space, now_ms())
                .await
                .map_err(|error| format!("read Projects space access: {error}"))?
                .iter()
                .filter(|member| member.status == MemberStatus::Active)
                .map(|member| member.person.contact_id())
                .collect(),
            Some(space),
        ),
        Home::Unresolved(_) => return Err(UNRESOLVED.to_string()),
    };
    participants.extend(
        super::task_agents::candidate_agents(
            pool,
            Some(owning_project(pool, table, key).await?.as_str()),
            space.as_ref(),
        )
        .await?
        .into_iter()
        .map(|agent| agent.participant_id),
    );
    Ok(participants)
}

/// The project row `key` of `table` belongs to: the project itself or the project of a task.
async fn owning_project(pool: &SqlitePool, table: TableId, key: &str) -> Result<String, String> {
    if table == PROJECTS_TABLE {
        return Ok(key.to_string());
    }
    sqlx::query_scalar("SELECT project_id FROM project_tasks WHERE id = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("read a task's project: {error}"))?
        .ok_or_else(|| UNRESOLVED.to_string())
}

/// This person's contact id, or nothing while the vault has no person identity.
async fn own_contact_id(pool: &SqlitePool) -> Result<Vec<String>, String> {
    Ok(own_person(pool)
        .await?
        .map(|own| own.contact_id())
        .into_iter()
        .collect())
}

/// Refuses unless this person may change working folder row `folder_id`.
#[cfg_attr(mobile, allow(dead_code))]
pub(crate) async fn require_folder(pool: &SqlitePool, folder_id: &str) -> Result<(), String> {
    require_row(pool, FOLDERS_TABLE, folder_id).await
}

/// The shared space row `key` of `table` lives in, a space still binding included, or `None`
/// for a personal row. Refuses a row whose home cannot be confirmed.
async fn shared_space(
    pool: &SqlitePool,
    table: TableId,
    key: &str,
) -> Result<Option<SpaceId>, String> {
    let engine = Engine::vault();
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("open Projects space read: {error}"))?;
    let home = Resolver::new()
        .resolve_materialized(&engine, &mut conn, table, key)
        .await
        .map_err(|error| format!("resolve Projects space: {error}"))?;
    match home {
        Home::Personal => Ok(None),
        Home::Space(space) | Home::Pending(space) => Ok(Some(space)),
        Home::Unresolved(_) => Err(UNRESOLVED.to_string()),
    }
}

/// The capability a change to a row of `table` needs, from the table's write rule, or `None`
/// for a personal table.
pub(crate) fn capability(table: TableId) -> Option<Capabilities> {
    Engine::vault()
        .manifest()
        .scope(table)
        .and_then(|scope| scope.write)
        .map(|rule| rule.capability.bits())
}

/// The capability each shared space asks for, with personal rows and rows of a space still
/// binding left out. Refuses a row whose home cannot be confirmed.
async fn needs(
    pool: &SqlitePool,
    writes: &[SharedWrite],
) -> Result<Vec<(SpaceId, Capabilities)>, String> {
    let engine = Engine::vault();
    let mut resolver = Resolver::new();
    let mut conn = None;
    let mut needs: Vec<(SpaceId, Capabilities)> = Vec::new();
    for write in writes {
        let Some(capability) = capability(write.table) else {
            continue;
        };
        let conn = match &mut conn {
            Some(conn) => conn,
            None => conn.insert(
                pool.acquire()
                    .await
                    .map_err(|error| format!("open Projects access check: {error}"))?,
            ),
        };
        let home = resolver
            .resolve_materialized(&engine, conn, write.home, &write.key)
            .await
            .map_err(|error| format!("resolve Projects access: {error}"))?;
        let space = match home {
            Home::Personal | Home::Pending(_) => continue,
            Home::Space(space) => space,
            Home::Unresolved(_) => return Err(UNRESOLVED.to_string()),
        };
        match needs.iter_mut().find(|(known, _)| *known == space) {
            Some((_, held)) => *held = held.union(capability),
            None => needs.push((space, capability)),
        }
    }
    Ok(needs)
}

/// Refuses unless `own` holds an active entry granting the capability in every space.
///
/// Expiry is judged against `now_ms`, this device's clock, so a grant near its expiry may pass
/// here and still be refused by a member whose clock is ahead; the engine's check on receipt
/// stays the authority.
async fn check_needs(
    pool: &SqlitePool,
    needs: &[(SpaceId, Capabilities)],
    own: Option<&PersonPublicKey>,
    now_ms: i64,
) -> Result<(), String> {
    let own = own.ok_or_else(|| NO_IDENTITY.to_string())?;
    for (space, capability) in needs {
        let members = members_of_space(pool, space, now_ms)
            .await
            .map_err(|error| format!("read Projects space access: {error}"))?;
        let permitted = members.iter().any(|member| {
            member.person == *own
                && member.status == MemberStatus::Active
                && member.capabilities.grants(*capability)
        });
        if !permitted {
            return Err(NOT_PERMITTED.to_string());
        }
    }
    Ok(())
}

/// This person's contact id, or `None` while the vault has no person identity.
pub(crate) async fn own_person_id(pool: &SqlitePool) -> Result<Option<String>, String> {
    Ok(own_person(pool).await?.map(|own| own.contact_id()))
}

async fn own_person(pool: &SqlitePool) -> Result<Option<PersonPublicKey>, String> {
    let key: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(pool)
            .await
            .map_err(|error| format!("read person identity: {error}"))?;
    Ok(key.and_then(|key| PersonPublicKey::from_text(&key).ok()))
}

/// Whether this person holds an active entry granting `capability` in `space`.
pub(crate) async fn holds(
    pool: &SqlitePool,
    space: &SpaceId,
    capability: Capabilities,
) -> Result<bool, String> {
    let own = own_person(pool).await?;
    match check_needs(pool, &[(*space, capability)], own.as_ref(), now_ms()).await {
        Ok(()) => Ok(true),
        Err(error) if error == NOT_PERMITTED || error == NO_IDENTITY => Ok(false),
        Err(error) => Err(error),
    }
}

fn now_ms() -> i64 {
    crate::vault::now_utc().timestamp_millis()
}

#[cfg(test)]
mod tests;
