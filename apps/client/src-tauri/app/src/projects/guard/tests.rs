//! Projects command guards against a migrated vault database: personal rows, each access level,
//! spaces still binding, unconfirmed homes, personal values and external folders in a shared
//! project, and the capability each table asks for.

use super::*;
use crate::contacts::tests::migrated_memory_pool;
use ganbaru_contacts::PersonKeyPair;
use ganbaru_projects::ProjectTaskUpdate;
use ganbaru_projects::task_copy::{ProjectTaskCopy, ProjectTaskCopyRequest};
use ganbaru_sync::manifest::vault::projects::{
    CHANGE_EVENTS_TABLE, CHECKLIST_TABLE, FIELDS_TABLE, PRIMARY_FOLDERS_TABLE, SECTIONS_TABLE,
    TASKS_TABLE, VIEWS_TABLE,
};

const NOW: i64 = 1_800_000_000_000;
const SHARED: &str = "project-guard-shared";
const PRIVATE: &str = "project-guard-private";
const CREATED: &str = "2027-01-01T00:00:00.000Z";

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

async fn insert_space(pool: &SqlitePool, id: SpaceId, parent: Option<SpaceId>) {
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, 'vault', ?, ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
    )
    .bind(id.as_bytes().as_slice())
    .bind(if parent.is_some() {
        "shared"
    } else {
        "personal"
    })
    .bind(parent.map(|parent| parent.as_bytes().to_vec()))
    .execute(pool)
    .await
    .unwrap();
}

async fn bind_project(pool: &SqlitePool, project: &str, id: SpaceId, state: &str) {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, ?, CASE WHEN ? = 'active' THEN 1 END)",
    )
    .bind(project)
    .bind(id.as_bytes().as_slice())
    .bind(state)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_person(pool: &SqlitePool, id: SpaceId, key: &PersonPublicKey, bits: u32) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
             admitted_revision, removed_revision)
         VALUES (?, ?, 0, ?, NULL, 1, NULL)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(bits))
    .execute(pool)
    .await
    .unwrap();
}

fn order(position: u32) -> String {
    ganbaru_sync_contracts::OrderKey::rank(position)
        .unwrap()
        .into_string()
}

/// Inserts project `id` with section `{id}-section`, status `{id}-status`, and task
/// `{id}-task`.
async fn insert_project(pool: &SqlitePool, id: &str) {
    sqlx::query("INSERT INTO projects (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
        .bind(id)
        .bind(id)
        .bind(CREATED)
        .bind(CREATED)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES (?, ?, 'Backlog', ?, ?, ?)",
    )
    .bind(format!("{id}-section"))
    .bind(id)
    .bind(CREATED)
    .bind(CREATED)
    .bind(order(1))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_statuses
            (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES (?, ?, 'Open', 'not_started', 0, ?, ?, ?)",
    )
    .bind(format!("{id}-status"))
    .bind(id)
    .bind(CREATED)
    .bind(CREATED)
    .bind(order(1))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO project_tasks
            (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
             created_at, updated_at)
         VALUES (?, ?, ?, ?, 'Task', ?, ?, ?, ?)",
    )
    .bind(format!("{id}-task"))
    .bind(id)
    .bind(format!("{id}-section"))
    .bind(format!("{id}-status"))
    .bind(order(1))
    .bind(order(1))
    .bind(CREATED)
    .bind(CREATED)
    .execute(pool)
    .await
    .unwrap();
}

/// A shared project where person 1 may view, person 2 may comment, person 3 may edit tasks,
/// and person 4 may also manage the space, next to a personal project.
async fn shared_project(pool: &SqlitePool, state: &str) -> SpaceId {
    insert_space(pool, space(1), None).await;
    insert_space(pool, space(2), Some(space(1))).await;
    insert_project(pool, SHARED).await;
    insert_project(pool, PRIVATE).await;
    bind_project(pool, SHARED, space(2), state).await;
    insert_person(pool, space(2), &person(1), 0).await;
    insert_person(pool, space(2), &person(2), Capabilities::COMMENT.bits()).await;
    let edit = Capabilities::COMMENT.union(Capabilities::EDIT_TASKS);
    insert_person(pool, space(2), &person(3), edit.bits()).await;
    let manage = edit.union(Capabilities::MANAGE_SPACE);
    insert_person(pool, space(2), &person(4), manage.bits()).await;
    space(2)
}

async fn check(pool: &SqlitePool, writes: &[SharedWrite], who: u8) -> Result<(), String> {
    let needs = needs(pool, writes).await?;
    check_needs(pool, &needs, Some(&person(who)), NOW).await
}

fn task_update(id: &str, due_reminder: Option<i64>) -> ProjectTaskUpdate {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "sectionId": format!("{}-section", id.trim_end_matches("-task")),
        "statusId": format!("{}-status", id.trim_end_matches("-task")),
        "parentTaskId": null,
        "title": "Task",
        "description": "",
        "priority": "",
        "taskType": "task",
        "dueDate": "2027-01-20",
        "dueReminderMinutes": due_reminder,
        "milestone": false,
    }))
    .unwrap()
}

#[test]
fn each_table_asks_for_its_write_rule_capability() {
    assert_eq!(capability(TASKS_TABLE), Some(Capabilities::EDIT_TASKS));
    assert_eq!(capability(CHECKLIST_TABLE), Some(Capabilities::EDIT_TASKS));
    assert_eq!(
        capability(CHANGE_EVENTS_TABLE),
        Some(Capabilities::EDIT_TASKS)
    );
    assert_eq!(capability(PROJECTS_TABLE), Some(Capabilities::MANAGE_SPACE));
    assert_eq!(capability(SECTIONS_TABLE), Some(Capabilities::MANAGE_SPACE));
    assert_eq!(capability(FIELDS_TABLE), Some(Capabilities::MANAGE_SPACE));
    assert_eq!(capability(VIEWS_TABLE), Some(Capabilities::MANAGE_SPACE));
    assert_eq!(capability(FOLDERS_TABLE), Some(Capabilities::MANAGE_SPACE));
    assert_eq!(capability(PRIMARY_FOLDERS_TABLE), None);
}

#[tokio::test]
async fn task_changes_need_edit_tasks_in_the_shared_project() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    let task = format!("{SHARED}-task");
    let writes = [
        SharedWrite::row(TASKS_TABLE, &task),
        SharedWrite::under(CHECKLIST_TABLE, TASKS_TABLE, &task),
    ];
    assert_eq!(check(&pool, &writes, 1).await, Err(NOT_PERMITTED.into()));
    assert_eq!(check(&pool, &writes, 2).await, Err(NOT_PERMITTED.into()));
    assert_eq!(check(&pool, &writes, 3).await, Ok(()));
    assert_eq!(check(&pool, &writes, 4).await, Ok(()));
    assert_eq!(check(&pool, &writes, 9).await, Err(NOT_PERMITTED.into()));
}

#[tokio::test]
async fn structure_changes_need_manage_space() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    let writes = [
        SharedWrite::row(PROJECTS_TABLE, SHARED),
        SharedWrite::row(SECTIONS_TABLE, &format!("{SHARED}-section")),
        SharedWrite::under(FIELDS_TABLE, PROJECTS_TABLE, SHARED),
    ];
    for write in &writes {
        let one = std::slice::from_ref(write);
        assert_eq!(check(&pool, one, 3).await, Err(NOT_PERMITTED.into()));
        assert_eq!(check(&pool, one, 4).await, Ok(()));
    }
}

#[tokio::test]
async fn personal_rows_and_binding_spaces_ask_nothing() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "pending").await;
    let writes = [
        SharedWrite::row(PROJECTS_TABLE, PRIVATE),
        SharedWrite::row(TASKS_TABLE, &format!("{PRIVATE}-task")),
        SharedWrite::row(PROJECTS_TABLE, SHARED),
        SharedWrite::row(TASKS_TABLE, &format!("{SHARED}-task")),
    ];
    assert!(needs(&pool, &writes).await.unwrap().is_empty());
    assert_eq!(require(&pool, &writes).await, Ok(()));
}

#[tokio::test]
async fn a_shared_change_without_an_identity_is_refused() {
    let pool = migrated_memory_pool().await;
    let id = shared_project(&pool, "active").await;
    let needs = [(id, Capabilities::EDIT_TASKS)];
    assert_eq!(
        check_needs(&pool, &needs, None, NOW).await,
        Err(NO_IDENTITY.into())
    );
}

#[tokio::test]
async fn a_row_whose_home_cannot_be_confirmed_is_refused() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    let writes = [SharedWrite::row(TASKS_TABLE, "task-missing")];
    assert_eq!(check(&pool, &writes, 4).await, Err(UNRESOLVED.into()));
}

#[tokio::test]
async fn reminders_are_refused_in_a_shared_project_only() {
    for state in ["active", "pending"] {
        let pool = migrated_memory_pool().await;
        shared_project(&pool, state).await;
        let shared = task_update(&format!("{SHARED}-task"), Some(30));
        assert_eq!(
            require_request(&pool, &shared).await,
            Err(PERSONAL_VALUE.into())
        );
        let private = task_update(&format!("{PRIVATE}-task"), Some(30));
        assert_eq!(require_request(&pool, &private).await, Ok(()));
    }
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "pending").await;
    let plain = task_update(&format!("{SHARED}-task"), None);
    assert_eq!(require_request(&pool, &plain).await, Ok(()));
}

#[tokio::test]
async fn a_reminder_the_task_already_holds_may_be_resent_in_a_shared_project() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "pending").await;
    let task = format!("{SHARED}-task");
    sqlx::query(
        "UPDATE project_tasks SET due_date = '2027-01-20', due_reminder_minutes = 30 WHERE id = ?",
    )
    .bind(&task)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        require_request(&pool, &task_update(&task, Some(30))).await,
        Ok(())
    );
    assert_eq!(
        require_request(&pool, &task_update(&task, Some(15))).await,
        Err(PERSONAL_VALUE.into())
    );
}

#[tokio::test]
async fn external_folders_are_refused_in_a_shared_project() {
    for state in ["active", "pending"] {
        let pool = migrated_memory_pool().await;
        shared_project(&pool, state).await;
        assert_eq!(
            require_external_folder_allowed(&pool, SHARED).await,
            Err(EXTERNAL_FOLDER.into())
        );
        assert_eq!(
            require_external_folder_allowed(&pool, PRIVATE).await,
            Ok(())
        );
    }
}

async fn insert_identity(pool: &SqlitePool, who: u8) {
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, ?)",
    )
    .bind(person(who).to_text())
    .bind(CREATED)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_shared_task_takes_only_active_members_as_assignees() {
    let pool = migrated_memory_pool().await;
    let id = shared_project(&pool, "active").await;
    insert_identity(&pool, 3).await;
    sqlx::query(
        "UPDATE sync_people SET removed_revision = 2 WHERE space_id = ? AND person_key = ?",
    )
    .bind(id.as_bytes().as_slice())
    .bind(person(2).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let task = format!("{SHARED}-task");
    for member in [1, 3, 4] {
        assert_eq!(
            require_assignable(&pool, &task, &person(member).contact_id()).await,
            Ok(()),
            "member {member}"
        );
    }
    for outsider in [2, 9] {
        assert_eq!(
            require_assignable(&pool, &task, &person(outsider).contact_id()).await,
            Err(NOT_ASSIGNABLE.into()),
            "person {outsider}"
        );
    }
    assert_eq!(
        require_assignable(&pool, "task-missing", &person(3).contact_id()).await,
        Err(UNRESOLVED.into())
    );
}

#[tokio::test]
async fn personal_and_binding_tasks_take_only_this_person() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "pending").await;
    for task in [format!("{PRIVATE}-task"), format!("{SHARED}-task")] {
        assert_eq!(
            require_assignable(&pool, &task, &person(3).contact_id()).await,
            Err(NOT_ASSIGNABLE.into()),
            "{task} without an identity"
        );
    }
    insert_identity(&pool, 3).await;
    for task in [format!("{PRIVATE}-task"), format!("{SHARED}-task")] {
        assert_eq!(
            require_assignable(&pool, &task, &person(3).contact_id()).await,
            Ok(()),
            "{task}"
        );
        assert_eq!(
            require_assignable(&pool, &task, &person(4).contact_id()).await,
            Err(NOT_ASSIGNABLE.into()),
            "{task}"
        );
    }
}

/// Copies a personal task assigned to and reviewed by a member and by someone the shared
/// project does not count into the shared project, as person `who`.
async fn copy_into_shared(who: u8) -> Result<ProjectTaskCopy, String> {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    insert_identity(&pool, who).await;
    for role in ["assignee", "reviewer"] {
        for person_id in [4, 9] {
            sqlx::query(
                "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
                 VALUES (?1, ?2, ?3, ?2 || '-' || ?3)",
            )
            .bind(format!("{PRIVATE}-task"))
            .bind(role)
            .bind(person(person_id).contact_id())
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    let request = ProjectTaskCopyRequest {
        task_id: format!("{PRIVATE}-task"),
        project_id: SHARED.to_string(),
        section_id: None,
        status_id: None,
    };
    crate::projects::task_copy::copy_task(&pool, &request).await
}

#[tokio::test]
async fn a_copy_needs_edit_tasks_under_the_destination_and_keeps_its_members_only() {
    for viewer_or_commenter in [1, 2] {
        assert_eq!(
            copy_into_shared(viewer_or_commenter).await,
            Err(NOT_PERMITTED.into()),
            "person {viewer_or_commenter}"
        );
    }
    let copy = copy_into_shared(3).await.expect("an editor copies");
    assert_eq!(copy.dropped_assignees, vec![person(9).contact_id()]);
    assert_eq!(copy.dropped_reviewers, vec![person(9).contact_id()]);
}

/// The participant id of a local agent numbered `seed`.
fn local_agent_id(seed: u8) -> String {
    format!("agent:{}", format!("{seed:02x}").repeat(16))
}

/// The id person `owner` publishes its agent `seed` under.
fn published_agent_id(owner: u8, seed: u8) -> String {
    ganbaru_sync_contracts::chat_agents::published_agent_key(
        &person(owner).contact_id(),
        &local_agent_id(seed),
    )
    .unwrap()
}

async fn insert_local_agent(pool: &SqlitePool, seed: u8, name: &str, archived: bool) {
    sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, archived_at, created_at, updated_at)
         VALUES (?, 'ai_agent', ?, ?, ?, ?)",
    )
    .bind(local_agent_id(seed))
    .bind(name)
    .bind(archived.then_some(CREATED))
    .bind(CREATED)
    .bind(CREATED)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES (?, 'codex', ?, ?)",
    )
    .bind(local_agent_id(seed))
    .bind(CREATED)
    .bind(CREATED)
    .execute(pool)
    .await
    .unwrap();
}

async fn publish_agent(pool: &SqlitePool, id: SpaceId, owner: u8, seed: u8, name: &str) {
    sqlx::query(
        "INSERT INTO collaboration_space_agents
           (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
         VALUES (?, ?, ?, ?, 120, 'Codex', ?)",
    )
    .bind(id.to_hex())
    .bind(person(owner).contact_id())
    .bind(published_agent_id(owner, seed))
    .bind(name)
    .bind(format!("space-agent:{owner}:{seed}"))
    .execute(pool)
    .await
    .unwrap();
}

/// Adds `agent_id` to the roster of `project`, the way Project settings does.
async fn on_roster(pool: &SqlitePool, project: &str, agent_id: &str) {
    sqlx::query(
        "INSERT INTO project_agents (project_id, agent_id, sync_key) VALUES (?1, ?2, ?1 || '/' || ?2)",
    )
    .bind(project)
    .bind(agent_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn name_on_task(pool: &SqlitePool, task: &str, participant_id: &str) {
    sqlx::query(
        "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
         VALUES (?1, 'assignee', ?2, ?1 || '-' || ?2)",
    )
    .bind(task)
    .bind(participant_id)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_personal_task_takes_this_persons_agents_that_are_not_archived() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, "active").await;
    insert_local_agent(&pool, 1, "Builder", false).await;
    insert_local_agent(&pool, 2, "Retired", true).await;
    insert_local_agent(&pool, 4, "Not added", false).await;
    publish_agent(&pool, space(2), 4, 3, "Shared helper").await;
    for agent in [
        local_agent_id(1),
        local_agent_id(2),
        published_agent_id(4, 3),
    ] {
        on_roster(&pool, PRIVATE, &agent).await;
    }
    let task = format!("{PRIVATE}-task");
    assert_eq!(
        require_assignable(&pool, &task, &local_agent_id(1)).await,
        Ok(())
    );
    for refused in [
        local_agent_id(2),
        published_agent_id(4, 3),
        local_agent_id(9),
        local_agent_id(4),
    ] {
        assert_eq!(
            require_assignable(&pool, &task, &refused).await,
            Err(NOT_ASSIGNABLE.into()),
            "{refused}"
        );
    }
}

#[tokio::test]
async fn a_shared_task_takes_only_the_agents_its_active_members_published() {
    for state in ["active", "pending"] {
        let pool = migrated_memory_pool().await;
        let id = shared_project(&pool, state).await;
        insert_identity(&pool, 3).await;
        insert_local_agent(&pool, 1, "Builder", false).await;
        publish_agent(&pool, id, 4, 3, "Shared helper").await;
        publish_agent(&pool, id, 2, 5, "Former helper").await;
        publish_agent(&pool, id, 4, 6, "Not added").await;
        for agent in [
            local_agent_id(1),
            published_agent_id(4, 3),
            published_agent_id(2, 5),
        ] {
            on_roster(&pool, SHARED, &agent).await;
        }
        sqlx::query(
            "UPDATE sync_people SET removed_revision = 2 WHERE space_id = ? AND person_key = ?",
        )
        .bind(id.as_bytes().as_slice())
        .bind(person(2).as_bytes().as_slice())
        .execute(&pool)
        .await
        .unwrap();
        let task = format!("{SHARED}-task");
        assert_eq!(
            require_all_assignable(&pool, &task, &[&published_agent_id(4, 3)]).await,
            Ok(()),
            "{state}"
        );
        for refused in [
            local_agent_id(1),
            published_agent_id(2, 5),
            published_agent_id(4, 6),
        ] {
            assert_eq!(
                require_assignable(&pool, &task, &refused).await,
                Err(NOT_ASSIGNABLE.into()),
                "{state} {refused}"
            );
        }
    }
}

#[tokio::test]
async fn the_agent_listing_offers_candidates_then_named_agents_the_project_no_longer_offers() {
    let pool = migrated_memory_pool().await;
    let id = shared_project(&pool, "active").await;
    insert_identity(&pool, 3).await;
    insert_local_agent(&pool, 1, "Builder", false).await;
    insert_local_agent(&pool, 2, "Retired", true).await;
    insert_local_agent(&pool, 4, "Not added", false).await;
    publish_agent(&pool, id, 4, 3, "Shared helper").await;
    publish_agent(&pool, id, 4, 6, "Not added").await;
    on_roster(&pool, PRIVATE, &local_agent_id(1)).await;
    on_roster(&pool, SHARED, &published_agent_id(4, 3)).await;
    name_on_task(&pool, &format!("{PRIVATE}-task"), &local_agent_id(2)).await;
    name_on_task(&pool, &format!("{SHARED}-task"), &local_agent_id(1)).await;
    name_on_task(&pool, &format!("{SHARED}-task"), &local_agent_id(7)).await;

    let personal = crate::projects::task_agents::task_agents(&pool, PRIVATE)
        .await
        .unwrap();
    let listed = personal
        .iter()
        .map(|agent| {
            (
                agent.participant_id.clone(),
                agent.name.clone(),
                agent.assignable,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        vec![
            (local_agent_id(1), Some("Builder".into()), true),
            (local_agent_id(2), Some("Retired".into()), false),
        ]
    );

    let shared = crate::projects::task_agents::task_agents(&pool, SHARED)
        .await
        .unwrap();
    let listed = shared
        .iter()
        .map(|agent| {
            (
                agent.participant_id.clone(),
                agent.name.clone(),
                agent.hue,
                agent.assignable,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        vec![
            (
                published_agent_id(4, 3),
                Some("Shared helper".into()),
                Some(120),
                true
            ),
            (local_agent_id(7), None, None, false),
            (local_agent_id(1), Some("Builder".into()), None, false),
        ]
    );
}
