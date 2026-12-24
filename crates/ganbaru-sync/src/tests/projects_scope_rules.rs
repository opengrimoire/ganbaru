//! Projects write rules judged in a shared project: a commenter neither edits nor moves a task,
//! an editor changes tasks but not the project, its structure, or its field definitions, a
//! history row names its writer, a shared project holds no personal Focus references and a
//! shared task no date reminder, a task row names only rows of its own space, and the primary
//! working folder choice stays personal.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{AccessLevel, Change, ChangeAction, SpaceId, TableId, creator_key};

use super::block_on;
use super::people::guest;
use super::projects::{CREATED, PROJECT, key, project_sql, task_sql};
use super::replica::{Replica, quoted, rank};
use super::write_rules::{SALT, last_change};
use crate::enforce::{
    AUTHOR, CAPABILITY, CREATOR_KEY, Denial, Judge, OUTSIDE_SPACE, Seen, Siblings, WITHHELD,
};
use crate::manifest::vault::projects::{
    CHANGE_EVENTS_TABLE, DEPENDENCIES, DEPENDENCIES_TABLE, FIELDS_TABLE, PRIMARY_FOLDERS_TABLE,
    PROJECTS_TABLE, SECTIONS_TABLE, STATUSES_TABLE, TAG_LINKS, TAG_LINKS_TABLE, TASKS_TABLE,
};
use crate::scope::{Home, Resolver};

/// The shared space the rules are judged in.
const SPACE: SpaceId = SpaceId::from_bytes([0x5d; 16]);
/// A project of the owner that roots no space.
const OTHER_PROJECT: &str = "project-other";
const OTHER_SECTION: &str = "section-other";
const OTHER_TAG: &str = "tag-other";

/// The shared project with two tasks, a tag, and a custom field, and an unshared project with a
/// section, a task, and a tag.
fn fixture_sql() -> String {
    let created = quoted(CREATED);
    format!(
        "{project}{task_a}{task_b}
         INSERT INTO project_tags (id, project_id, name, created_at, updated_at, order_key)
         VALUES ('tag-shared', {project_id}, 'Shared', {created}, {created}, {first});
         INSERT INTO project_custom_fields
             (id, project_id, name, field_type, created_at, updated_at, order_key)
         VALUES ('field-notes', {project_id}, 'Notes', 'text', {created}, {created}, {first});
         INSERT INTO projects (id, name, created_at, updated_at)
         VALUES ({other}, 'Private', {created}, {created});
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES ({other_section}, {other}, 'Mine', {created}, {created}, {first});
         INSERT INTO project_tags (id, project_id, name, created_at, updated_at, order_key)
         VALUES ({other_tag}, {other}, 'Mine', {created}, {created}, {first});",
        project = project_sql(),
        task_a = task_sql("task-a", "First", 1),
        task_b = task_sql("task-b", "Second", 2),
        project_id = quoted(PROJECT),
        other = quoted(OTHER_PROJECT),
        other_section = quoted(OTHER_SECTION),
        other_tag = quoted(OTHER_TAG),
        first = quoted(&rank(1)),
    )
}

/// The anchor holding the fixture, sealed while the project roots no space yet.
async fn fixture() -> Replica {
    let mut anchor = Replica::anchor(0, SALT).await;
    anchor.exec(&fixture_sql()).await;
    anchor.seal().await.unwrap();
    anchor
}

/// Runs `sql` on `replica`, seals it, and returns the change sealed for row `key` of `table`.
async fn sealed(replica: &mut Replica, sql: &str, table: TableId, key: &str) -> Change {
    replica.exec(sql).await;
    replica.seal().await.unwrap();
    last_change(replica, table, key).await
}

/// Records the shared space on `replica`, rooted at the shared project and bound.
async fn share_project(replica: &mut Replica) {
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         VALUES (?, ?, 'shared', ?, 1)",
    )
    .bind(SPACE.as_bytes().as_slice())
    .bind(super::replica::VAULT_ID)
    .bind(replica.ctx.space.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, 'active', 1)",
    )
    .bind(PROJECT)
    .bind(SPACE.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
}

/// Why `change` written by `key` holding `level` is denied in the shared project.
async fn judged(
    replica: &mut Replica,
    key: PersonPublicKey,
    level: AccessLevel,
    change: &Change,
) -> Option<Denial> {
    Judge::member(SPACE, key, level.capabilities())
        .denies(
            &replica.engine,
            &mut replica.conn,
            change,
            Siblings::of(std::slice::from_ref(change)),
            Seen::Local,
            true,
        )
        .await
        .unwrap()
}

/// SQL adding the history row `id` of task-a naming `actor`, or no one.
fn history_sql(id: &str, actor: Option<&str>) -> String {
    format!(
        "INSERT INTO project_task_change_events
             (id, task_id, event_type, field_name, old_value, new_value, actor_person_id,
              occurred_at)
         VALUES ({id}, 'task-a', 'updated', 'title', 'First', 'Renamed', {actor}, {created});",
        id = quoted(id),
        actor = actor.map_or_else(|| "NULL".to_string(), quoted),
        created = quoted(CREATED),
    )
}

#[test]
fn a_commenter_changes_no_task_and_an_editor_changes_tasks_but_not_the_project_structure() {
    block_on(async {
        let mut anchor = fixture().await;
        let rename = sealed(
            &mut anchor,
            "UPDATE project_tasks SET title = 'Renamed' WHERE id = 'task-a'",
            TASKS_TABLE,
            "task-a",
        )
        .await;
        let moved = sealed(
            &mut anchor,
            "UPDATE project_tasks SET section_id = 'section-b' WHERE id = 'task-a'",
            TASKS_TABLE,
            "task-a",
        )
        .await;
        let status = sealed(
            &mut anchor,
            "UPDATE project_statuses SET name = 'Doing' WHERE id = 'status-open'",
            STATUSES_TABLE,
            "status-open",
        )
        .await;
        let section = sealed(
            &mut anchor,
            "UPDATE project_sections SET name = 'Later' WHERE id = 'section-b'",
            SECTIONS_TABLE,
            "section-b",
        )
        .await;
        let field = sealed(
            &mut anchor,
            "DELETE FROM project_custom_fields WHERE id = 'field-notes'",
            FIELDS_TABLE,
            "field-notes",
        )
        .await;
        let project = sealed(
            &mut anchor,
            &format!(
                "UPDATE projects SET name = 'Relaunch' WHERE id = {}",
                quoted(PROJECT)
            ),
            PROJECTS_TABLE,
            PROJECT,
        )
        .await;
        share_project(&mut anchor).await;
        let member = guest(0x91).public_key();

        for change in [&rename, &moved] {
            for level in [AccessLevel::CanView, AccessLevel::CanComment] {
                assert_eq!(
                    judged(&mut anchor, member, level, change).await,
                    Some(CAPABILITY),
                    "{level:?} {change:?}"
                );
            }
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::CanEdit, change).await,
                None,
                "{change:?}"
            );
        }
        for change in [&status, &section, &field, &project] {
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::CanEdit, change).await,
                Some(CAPABILITY),
                "{change:?}"
            );
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::FullAccess, change).await,
                None,
                "{change:?}"
            );
        }
    });
}

#[test]
fn a_task_history_row_names_its_writer() {
    block_on(async {
        let mut anchor = fixture().await;
        let member = guest(0x92).public_key();
        let member_id = member.contact_id();
        let other = guest(0x93).public_key().contact_id();
        let mut history = async |unique: &str, key_person: &str, actor: Option<&str>| {
            let key = creator_key("task-change", key_person, unique)
                .unwrap()
                .into_string();
            sealed(
                &mut anchor,
                &history_sql(&key, actor),
                CHANGE_EVENTS_TABLE,
                &key,
            )
            .await
        };
        let own = history("own", &member_id, Some(&member_id)).await;
        let forged = history("other", &member_id, Some(&other)).await;
        let anonymous = history("anonymous", &member_id, None).await;
        let foreign_key = history("foreign", &other, Some(&member_id)).await;
        share_project(&mut anchor).await;

        assert_eq!(
            judged(&mut anchor, member, AccessLevel::CanEdit, &own).await,
            None
        );
        for change in [&forged, &anonymous] {
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::CanEdit, change).await,
                Some(AUTHOR),
                "{change:?}"
            );
        }
        assert_eq!(
            judged(&mut anchor, member, AccessLevel::CanEdit, &foreign_key).await,
            Some(CREATOR_KEY),
            "a row under another person's key is refused even when it names its writer"
        );
        assert_eq!(
            judged(&mut anchor, member, AccessLevel::CanComment, &own).await,
            Some(CAPABILITY)
        );
    });
}

#[test]
fn a_shared_project_holds_no_focus_references_and_a_shared_task_no_reminder() {
    block_on(async {
        let mut anchor = fixture().await;
        let project_update =
            |set: &str| format!("UPDATE projects SET {set} WHERE id = {}", quoted(PROJECT));
        let mut personal = Vec::new();
        for column in [
            "focus_playlist_id",
            "break_playlist_id",
            "work_environment_id",
            "blocker_ruleset_id",
        ] {
            personal.push(
                sealed(
                    &mut anchor,
                    &project_update(&format!("{column} = 'mine'")),
                    PROJECTS_TABLE,
                    PROJECT,
                )
                .await,
            );
        }
        let cleared = sealed(
            &mut anchor,
            &project_update(
                "focus_playlist_id = NULL, break_playlist_id = NULL, \
                 work_environment_id = NULL, blocker_ruleset_id = NULL",
            ),
            PROJECTS_TABLE,
            PROJECT,
        )
        .await;
        let dated = sealed(
            &mut anchor,
            "UPDATE project_tasks SET due_date = '2027-02-01' WHERE id = 'task-a'",
            TASKS_TABLE,
            "task-a",
        )
        .await;
        for column in ["start_reminder_minutes", "due_reminder_minutes"] {
            anchor
                .exec(&format!(
                    "UPDATE project_tasks SET start_date = '2027-01-15', due_date = '2027-01-20', {column} = 30
                     WHERE id = 'task-b'"
                ))
                .await;
            anchor.seal().await.unwrap();
            personal.push(last_change(&mut anchor, TASKS_TABLE, "task-b").await);
            anchor
                .exec(&format!(
                    "UPDATE project_tasks SET {column} = NULL WHERE id = 'task-b'"
                ))
                .await;
            anchor.seal().await.unwrap();
        }
        share_project(&mut anchor).await;
        let member = guest(0x94).public_key();

        for change in &personal {
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::Owner, change).await,
                Some(WITHHELD),
                "{change:?}"
            );
        }
        assert_eq!(
            judged(&mut anchor, member, AccessLevel::FullAccess, &cleared).await,
            None
        );
        assert_eq!(
            judged(&mut anchor, member, AccessLevel::CanEdit, &dated).await,
            None
        );
    });
}

#[test]
fn a_shared_task_dependency_or_tag_link_names_only_rows_of_its_space() {
    block_on(async {
        let mut anchor = fixture().await;
        let created = quoted(CREATED);
        anchor
            .exec(&format!(
                "INSERT INTO project_tasks
                     (id, project_id, section_id, status_id, title, section_order_key,
                      status_order_key, created_at, updated_at)
                 SELECT 'task-other', {other}, {section}, 'status-open', 'Mine', {first},
                        {first}, {created}, {created};",
                other = quoted(OTHER_PROJECT),
                section = quoted(OTHER_SECTION),
                first = quoted(&rank(1)),
            ))
            .await;
        anchor.seal().await.unwrap();
        let foreign_section = sealed(
            &mut anchor,
            &format!(
                "UPDATE project_tasks SET section_id = {} WHERE id = 'task-a'",
                quoted(OTHER_SECTION)
            ),
            TASKS_TABLE,
            "task-a",
        )
        .await;
        let foreign_parent = sealed(
            &mut anchor,
            "UPDATE project_tasks SET section_id = 'section-a', parent_task_id = 'task-other'
             WHERE id = 'task-b'",
            TASKS_TABLE,
            "task-b",
        )
        .await;
        let dependency = |blocked: &str| {
            format!(
                "INSERT INTO project_task_dependencies
                     (id, sync_key, blocking_task_id, blocked_task_id, dependency_type, created_at)
                 VALUES ({key}, {key}, 'task-a', {blocked}, 'blocks', {created});",
                key = quoted(&key(&DEPENDENCIES, &["task-a", blocked])),
                blocked = quoted(blocked),
            )
        };
        let tag_link = |tag: &str| {
            format!(
                "INSERT INTO project_task_tag_links (task_id, tag_id, sync_key, created_at)
                 VALUES ('task-a', {tag}, {key}, {created});",
                tag = quoted(tag),
                key = quoted(&key(&TAG_LINKS, &["task-a", tag])),
            )
        };
        let inside_dependency = sealed(
            &mut anchor,
            &dependency("task-b"),
            DEPENDENCIES_TABLE,
            &key(&DEPENDENCIES, &["task-a", "task-b"]),
        )
        .await;
        let outside_dependency = sealed(
            &mut anchor,
            &dependency("task-other"),
            DEPENDENCIES_TABLE,
            &key(&DEPENDENCIES, &["task-a", "task-other"]),
        )
        .await;
        let inside_tag = sealed(
            &mut anchor,
            &tag_link("tag-shared"),
            TAG_LINKS_TABLE,
            &key(&TAG_LINKS, &["task-a", "tag-shared"]),
        )
        .await;
        let outside_tag = sealed(
            &mut anchor,
            &tag_link(OTHER_TAG),
            TAG_LINKS_TABLE,
            &key(&TAG_LINKS, &["task-a", OTHER_TAG]),
        )
        .await;
        share_project(&mut anchor).await;
        let member = guest(0x95).public_key();

        for change in [&inside_dependency, &inside_tag] {
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::CanEdit, change).await,
                None,
                "{change:?}"
            );
        }
        for change in [
            &foreign_section,
            &foreign_parent,
            &outside_dependency,
            &outside_tag,
        ] {
            assert_eq!(
                judged(&mut anchor, member, AccessLevel::CanEdit, change).await,
                Some(OUTSIDE_SPACE),
                "{change:?}"
            );
        }

        // A create of the recorded section carried beside the task does not move it inside.
        let forged = last_change(&mut anchor, SECTIONS_TABLE, OTHER_SECTION).await;
        assert_eq!(forged.action, ChangeAction::Create);
        let changes = [foreign_section, forged];
        let denial = Judge::member(SPACE, member, AccessLevel::CanEdit.capabilities())
            .denies(
                &anchor.engine,
                &mut anchor.conn,
                &changes[0],
                Siblings::of(&changes),
                Seen::Local,
                true,
            )
            .await
            .unwrap();
        assert_eq!(denial, Some(OUTSIDE_SPACE));
    });
}

#[test]
fn the_primary_working_folder_choice_of_a_shared_project_stays_personal() {
    block_on(async {
        let mut anchor = fixture().await;
        let created = quoted(CREATED);
        anchor
            .exec(&format!(
                "INSERT INTO project_working_folders
                     (id, project_id, display_name, kind, managed_relative_path, created_at,
                      updated_at)
                 VALUES ('working-folder:project-shared', {project}, 'Launch', 'managed',
                         'projects/project-shared', {created}, {created});
                 INSERT INTO project_primary_working_folders
                     (project_id, working_folder_id, created_at, updated_at)
                 VALUES ({project}, 'working-folder:project-shared', {created}, {created});",
                project = quoted(PROJECT),
            ))
            .await;
        anchor.seal().await.unwrap();
        share_project(&mut anchor).await;
        let mut resolver = Resolver::new();
        let mut homes = Vec::new();
        for (table, key) in [
            (PROJECTS_TABLE, PROJECT),
            (TASKS_TABLE, "task-a"),
            (PRIMARY_FOLDERS_TABLE, PROJECT),
        ] {
            homes.push(
                resolver
                    .resolve(&anchor.engine, &mut anchor.conn, table, key)
                    .await
                    .unwrap(),
            );
        }
        assert_eq!(
            homes,
            vec![Home::Space(SPACE), Home::Space(SPACE), Home::Personal]
        );
    });
}
