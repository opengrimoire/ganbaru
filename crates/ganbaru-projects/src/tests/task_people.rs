use super::*;
use crate::custom_fields::update_custom_field_value_with_history;
use crate::keys::task_person_key;
use crate::person::{ParticipantKind, local_person_id};
use crate::task_people::{TaskPersonRole, add_task_person, list_task_people, remove_task_person};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_sync::domains::projects::{MAX_PERSON_ENTRIES, MAX_PERSON_NAME_CHARS};
use sqlx::SqliteConnection;

/// Ordinal, person id, agent id, and name of a stored person field entry.
type StoredPersonEntry = (i64, Option<String>, Option<String>, Option<String>);
/// Field name, old value, new value, and actor of a task change event.
type TaskChange = (String, Option<String>, Option<String>, Option<String>);

fn public_key(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn person_of(seed: u8) -> String {
    public_key(seed).contact_id()
}

async fn insert_identity(pool: &SqlitePool, seed: u8) {
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, '2026-01-01T00:00:00.000Z')",
    )
    .bind(public_key(seed).to_text())
    .execute(pool)
    .await
    .unwrap();
}

async fn actors(pool: &SqlitePool, task_id: &str) -> Vec<Option<String>> {
    sqlx::query_scalar(
        "SELECT actor_person_id FROM project_task_change_events
         WHERE task_id = ? AND field_name = 'assignees' ORDER BY rowid",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn person_field(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO project_custom_fields (id, project_id, name, field_type, order_key)
         VALUES ('owner', 'project-a', 'Owner', 'person', 'a1'),
                ('note', 'project-a', 'Note', 'text', 'a2')",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn member(person_id: &str) -> ProjectCustomFieldPersonEntry {
    ProjectCustomFieldPersonEntry::Member {
        person_id: person_id.to_string(),
    }
}

fn outside(name: &str) -> ProjectCustomFieldPersonEntry {
    ProjectCustomFieldPersonEntry::Outside {
        name: name.to_string(),
    }
}

fn person_value(
    field_id: &str,
    text: Option<&str>,
    entries: Vec<ProjectCustomFieldPersonEntry>,
) -> ProjectCustomFieldValueUpdate {
    ProjectCustomFieldValueUpdate {
        task_id: "task-a".to_string(),
        field_id: field_id.to_string(),
        text_value: text.map(str::to_string),
        number_value: None,
        date_value: None,
        checkbox_value: None,
        person_entries: entries,
        option_ids: Vec::new(),
    }
}

async fn set_person_value(
    pool: &SqlitePool,
    value: &ProjectCustomFieldValueUpdate,
) -> Result<(), String> {
    let mut tx = pool.begin().await.unwrap();
    update_custom_field_value_with_history(&mut tx, value).await?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn stored_entries(pool: &SqlitePool) -> Vec<(i64, Option<String>, Option<String>)> {
    sqlx::query_as(
        "SELECT entry.ordinal, entry.person_id, entry.name
         FROM project_custom_field_person_values AS entry
         JOIN project_custom_field_values AS value ON value.sync_key = entry.value_key
         WHERE value.task_id = 'task-a' AND value.field_id = 'owner'
         ORDER BY entry.ordinal",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[test]
fn assigning_a_person_lists_them_and_records_the_actor() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_identity(&pool, 1).await;
        let person = person_of(2);

        let mutation = add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        assert_eq!(mutation.task_people.len(), 1);
        assert_eq!(mutation.task_people[0].participant_id, person);
        let listed = list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(actors(&pool, "task-a").await, vec![Some(person_of(1))]);
        let key: String =
            sqlx::query_scalar("SELECT sync_key FROM project_task_people WHERE role = 'assignee'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(key, task_person_key("task-a", "assignee", &person).unwrap());
    });
}

#[test]
fn assigning_the_same_person_twice_writes_one_row_and_one_event() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let person = person_of(2);

        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();
        let again = add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person,
        )
        .await
        .unwrap();

        assert_eq!(
            list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            again
                .task_change_events
                .iter()
                .all(|event| event.field_name.as_deref() == Some("assignees"))
        );
        assert_eq!(actors(&pool, "task-a").await.len(), 1);
    });
}

#[test]
fn events_have_no_actor_until_the_vault_has_a_person_identity() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let mut connection = pool.acquire().await.unwrap();
        assert_eq!(local_person_id(&mut connection).await.unwrap(), None);
        drop(connection);

        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person_of(2),
        )
        .await
        .unwrap();

        assert_eq!(actors(&pool, "task-a").await, vec![None]);
    });
}

/// Keys and values of every assignee history row, by rowid.
async fn assignee_events(
    connection: &mut SqliteConnection,
) -> Vec<(i64, String, Option<String>, String)> {
    sqlx::query_as(
        "SELECT rowid, id, actor_person_id, coalesce(new_value, '') || ':' || occurred_at
         FROM project_task_change_events WHERE field_name = 'assignees' ORDER BY rowid",
    )
    .fetch_all(&mut *connection)
    .await
    .unwrap()
}

#[test]
fn history_keys_commit_to_the_actor_and_stay_plain_without_an_identity() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person_of(2),
        )
        .await
        .unwrap();
        insert_identity(&pool, 1).await;
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person_of(3),
        )
        .await
        .unwrap();

        let mut connection = pool.acquire().await.unwrap();
        let events = assignee_events(&mut connection).await;
        assert_eq!(events.len(), 2);
        let (plain, bound) = (&events[0].1, &events[1].1);
        assert_eq!(ganbaru_sync_contracts::key_creator_tag(plain), None);
        assert!(ganbaru_sync_contracts::key_commits_to(bound, &person_of(1)));
        assert!(!ganbaru_sync_contracts::key_commits_to(
            bound,
            &person_of(2)
        ));
        assert!(bound.starts_with(&format!("{}:", crate::keys::CHANGE_EVENT_KEY_PREFIX)));
        let again = crate::keys::change_event_key(Some(&person_of(1))).unwrap();
        assert_ne!(&again, bound);
    });
}

#[test]
fn sharing_adopts_history_with_no_actor_under_the_sharers_key() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        for person in [2, 3] {
            add_task_person(
                &pool,
                TaskPersonRole::Assignee,
                "task-a".to_string(),
                person_of(person),
            )
            .await
            .unwrap();
        }
        insert_identity(&pool, 4).await;
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person_of(5),
        )
        .await
        .unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let before = assignee_events(&mut connection).await;
        let sharer = person_of(1);

        let refused =
            crate::adopt_unattributed_activity(&mut connection, "project-a", "not-a-person").await;
        assert!(refused.is_err());
        assert_eq!(assignee_events(&mut connection).await, before);

        let adopted = crate::adopt_unattributed_activity(&mut connection, "project-a", &sharer)
            .await
            .unwrap();
        assert_eq!(adopted, 2);
        let after = assignee_events(&mut connection).await;
        assert_eq!(after.len(), before.len());
        for (old, new) in before.iter().zip(&after) {
            // Each row keeps its rowid, values, and time.
            assert_eq!((old.0, &old.3), (new.0, &new.3));
        }
        for (old, adopted) in before.iter().zip(&after).take(2) {
            assert_eq!(adopted.2.as_deref(), Some(sharer.as_str()));
            assert!(ganbaru_sync_contracts::key_commits_to(&adopted.1, &sharer));
            // Every device of the sharer derives the same key from the old one.
            assert_eq!(
                adopted.1,
                crate::keys::adopted_change_event_key(&sharer, &old.1).unwrap()
            );
        }
        // A row that names another person keeps its key and actor.
        assert_eq!(after[2], before[2]);

        let again = crate::adopt_unattributed_activity(&mut connection, "project-a", &sharer)
            .await
            .unwrap();
        assert_eq!(again, 0);
        assert_eq!(assignee_events(&mut connection).await, after);
    });
}

#[test]
fn unassigning_removes_the_row_reports_it_and_records_history() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_identity(&pool, 1).await;
        let person = person_of(2);
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        let mutation = remove_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        assert!(
            list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(mutation.removals.len(), 1);
        assert_eq!(actors(&pool, "task-a").await.len(), 2);

        let noop = remove_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person,
        )
        .await
        .unwrap();
        assert!(noop.task_change_events.is_empty());
        assert_eq!(actors(&pool, "task-a").await.len(), 2);
    });
}

#[test]
fn deleting_a_task_removes_its_assignees() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-c".to_string(),
            person_of(2),
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM project_tasks WHERE id = 'task-c'")
            .execute(&pool)
            .await
            .unwrap();

        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM project_task_people")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 0);
    });
}

#[test]
fn assigning_refuses_a_malformed_person_id_and_a_missing_task() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        for bad in [
            "",
            "participant:not-a-person",
            "person:short",
            "not-a-person",
        ] {
            let result = add_task_person(
                &pool,
                TaskPersonRole::Assignee,
                "task-a".to_string(),
                bad.to_string(),
            )
            .await;
            assert_eq!(
                result.err().as_deref(),
                Some("participant_id must be a person id or an agent id"),
                "{bad}"
            );
        }
        let missing = add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "missing".to_string(),
            person_of(2),
        )
        .await;
        assert_eq!(missing.err().as_deref(), Some("project task not found"));
        assert!(
            list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn the_schema_refuses_an_assignee_that_is_not_a_person_id() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        let result = sqlx::query(
            "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
             VALUES ('task-a', 'assignee', 'participant:not-a-person', 'k')",
        )
        .execute(&pool)
        .await;

        assert!(result.is_err());
    });
}

#[test]
fn a_person_field_stores_members_and_outside_names_in_order() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;
        let (first, second) = (person_of(2), person_of(3));

        set_person_value(
            &pool,
            &person_value(
                "owner",
                None,
                vec![
                    member(&first),
                    outside("  Dana  "),
                    member(&second),
                    member(&first),
                    outside("Dana"),
                ],
            ),
        )
        .await
        .unwrap();

        assert_eq!(
            stored_entries(&pool).await,
            vec![
                (0, Some(first.clone()), None),
                (1, None, Some("Dana".to_string())),
                (2, Some(second.clone()), None),
            ]
        );
        let history: (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT old_value, new_value FROM project_task_change_events
             WHERE task_id = 'task-a' AND field_name = 'custom_field:Owner'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(history, (None, Some(format!("{first}, Dana, {second}"))));
    });
}

#[test]
fn a_person_value_reads_back_its_entries_and_clears_when_empty() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;
        let person = person_of(2);

        let rows = crate::custom_fields::update_custom_field_value(
            &pool,
            person_value("owner", None, vec![outside("Dana"), member(&person)]),
        )
        .await
        .unwrap();
        assert_eq!(rows.custom_field_values.len(), 1);
        assert_eq!(
            rows.custom_field_values[0].person_entries,
            vec![outside("Dana"), member(&person)]
        );

        set_person_value(&pool, &person_value("owner", None, Vec::new()))
            .await
            .unwrap();
        let values: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM project_custom_field_values WHERE field_id = 'owner'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(values, 0);
        assert!(stored_entries(&pool).await.is_empty());
    });
}

#[test]
fn a_person_field_refuses_text_and_other_fields_refuse_entries() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;

        assert!(
            set_person_value(&pool, &person_value("owner", Some("Ana"), Vec::new()))
                .await
                .is_err()
        );
        assert!(
            set_person_value(
                &pool,
                &person_value("note", None, vec![member(&person_of(2))])
            )
            .await
            .is_err()
        );
        assert!(
            set_person_value(&pool, &person_value("note", None, vec![outside("Dana")]))
                .await
                .is_err()
        );
    });
}

#[test]
fn a_person_field_refuses_malformed_entries() {
    let validate = |entries| {
        crate::validation::validate_custom_field_value_update(&person_value("owner", None, entries))
    };

    assert_eq!(
        validate(vec![member("Ana")]),
        Err("person_id must be a person id".to_string())
    );
    assert!(validate(vec![outside("   ")]).is_err());
    assert!(validate(vec![outside(&"n".repeat(MAX_PERSON_NAME_CHARS + 1))]).is_err());
    assert!(validate(vec![outside(&"n".repeat(MAX_PERSON_NAME_CHARS))]).is_ok());
    assert!(
        validate(
            (0..=MAX_PERSON_ENTRIES)
                .map(|index| outside(&format!("Name {index}")))
                .collect()
        )
        .is_err()
    );
}

#[test]
fn task_reads_carry_assignees_and_count_assigned_tasks() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let person = person_of(2);
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        let detail = crate::task_views::load_task_detail(&pool, "task-a")
            .await
            .unwrap();
        assert_eq!(detail.task_people.len(), 1);
        assert_eq!(detail.task_people[0].participant_id, person);
        let other = crate::task_views::load_task_detail(&pool, "task-b")
            .await
            .unwrap();
        assert!(other.task_people.is_empty());

        let relationships = crate::workspace::load_optional_data(
            &pool,
            Some("project-a"),
            ProjectOptionalDataKind::Relationships,
        )
        .await
        .unwrap();
        assert_eq!(relationships.task_people.len(), 1);
        assert_eq!(relationships.task_people[0].task_id, "task-a");

        let page =
            crate::task_views::load_task_view(&pool, super::task_views::list_task_view_request(50))
                .await
                .unwrap();
        assert_eq!(page.task_people.len(), 1);
        let assignee = page
            .column_calculations
            .iter()
            .find(|entry| entry.column == "assignee")
            .unwrap();
        assert_eq!(assignee.filled, 1);
        assert!(assignee.total > 1);
    });
}

#[test]
fn reviewers_are_kept_apart_from_assignees_with_their_own_key_and_history() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        insert_identity(&pool, 1).await;
        let person = person_of(2);

        let added = add_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        assert_eq!(added.task_people.len(), 1);
        assert_eq!(added.task_people[0].role, "reviewer");
        assert_eq!(added.task_people[0].participant_id, person);
        assert!(
            list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
                .await
                .unwrap()
                .is_empty()
        );
        let key: String = sqlx::query_scalar("SELECT sync_key FROM project_task_people")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(key, task_person_key("task-a", "reviewer", &person).unwrap());
        assert_ne!(key, task_person_key("task-a", "assignee", &person).unwrap());
        let events: Vec<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT field_name, new_value, actor_person_id FROM project_task_change_events
             WHERE task_id = 'task-a' ORDER BY rowid",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![(
                Some("reviewers".to_string()),
                Some(person.clone()),
                Some(person_of(1))
            )]
        );

        // The same person may assign and review one task.
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();
        let removed = remove_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();
        assert!(matches!(
            removed.removals.as_slice(),
            [ProjectMutationRemoval::TaskPerson { task_id, role: TaskPersonRole::Reviewer, participant_id: person_id }]
                if task_id == "task-a" && *person_id == person
        ));
        assert!(
            list_task_people(&pool, TaskPersonRole::Reviewer, "task-a")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
                .await
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn reviewing_refuses_a_malformed_person_id_and_the_schema_refuses_one_too() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        let result = add_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "task-a".to_string(),
            "not-a-person".to_string(),
        )
        .await;
        assert_eq!(
            result.err().as_deref(),
            Some("participant_id must be a person id or an agent id")
        );
        let missing = add_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "missing".to_string(),
            person_of(2),
        )
        .await;
        assert_eq!(missing.err().as_deref(), Some("project task not found"));
        let raw = sqlx::query(
            "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
             VALUES ('task-a', 'reviewer', 'participant:not-a-person', 'k')",
        )
        .execute(&pool)
        .await;
        assert!(raw.is_err());
    });
}

#[test]
fn deleting_a_task_removes_its_reviewers() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        add_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "task-c".to_string(),
            person_of(2),
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM project_tasks WHERE id = 'task-c'")
            .execute(&pool)
            .await
            .unwrap();

        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM project_task_people")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 0);
    });
}

#[test]
fn task_reads_carry_reviewers_and_count_reviewed_tasks() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let person = person_of(2);
        add_task_person(
            &pool,
            TaskPersonRole::Reviewer,
            "task-b".to_string(),
            person.clone(),
        )
        .await
        .unwrap();

        let detail = crate::task_views::load_task_detail(&pool, "task-b")
            .await
            .unwrap();
        assert_eq!(detail.task_people.len(), 1);
        assert_eq!(detail.task_people[0].participant_id, person);
        assert_eq!(detail.task_people[0].role, "reviewer");

        let relationships = crate::workspace::load_optional_data(
            &pool,
            Some("project-a"),
            ProjectOptionalDataKind::Relationships,
        )
        .await
        .unwrap();
        assert_eq!(relationships.task_people.len(), 1);
        assert_eq!(relationships.task_people[0].role, "reviewer");

        let page =
            crate::task_views::load_task_view(&pool, super::task_views::list_task_view_request(50))
                .await
                .unwrap();
        assert_eq!(page.task_people.len(), 1);
        let reviewer = page
            .column_calculations
            .iter()
            .find(|entry| entry.column == "reviewer")
            .unwrap();
        assert_eq!(reviewer.filled, 1);
        assert!(reviewer.total > 1);
    });
}

const NAMED_AGENT: &str = "agent:0123456789abcdef0123456789abcdef";
const LINE_AGENT: &str = "agent-model:0123456789abcdef0123456789abcdef";

#[test]
fn an_agent_is_named_as_an_assignee_and_a_reviewer_by_its_participant_id() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let person = person_of(2);

        for (role, agent) in [
            (TaskPersonRole::Assignee, NAMED_AGENT),
            (TaskPersonRole::Reviewer, LINE_AGENT),
        ] {
            let added = add_task_person(&pool, role, "task-a".to_string(), agent.to_string())
                .await
                .unwrap();
            assert_eq!(added.task_people[0].kind, ParticipantKind::Agent);
            assert_eq!(added.task_people[0].participant_id, agent);
            let key: String = sqlx::query_scalar(
                "SELECT sync_key FROM project_task_people WHERE participant_id = ?",
            )
            .bind(agent)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                key,
                task_person_key("task-a", role.as_str(), agent).unwrap()
            );
        }
        add_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            person.clone(),
        )
        .await
        .unwrap();
        let assignees = list_task_people(&pool, TaskPersonRole::Assignee, "task-a")
            .await
            .unwrap();
        let kinds: Vec<(ParticipantKind, &str)> = assignees
            .iter()
            .map(|row| (row.kind, row.participant_id.as_str()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (ParticipantKind::Agent, NAMED_AGENT),
                (ParticipantKind::Person, person.as_str())
            ]
        );

        let removed = remove_task_person(
            &pool,
            TaskPersonRole::Assignee,
            "task-a".to_string(),
            NAMED_AGENT.to_string(),
        )
        .await
        .unwrap();
        assert!(matches!(
            removed.removals.as_slice(),
            [ProjectMutationRemoval::TaskPerson { participant_id, .. }] if participant_id == NAMED_AGENT
        ));
        let history: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT old_value, new_value FROM project_task_change_events
             WHERE task_id = 'task-a' AND field_name = 'assignees' ORDER BY rowid",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(history[0], (None, Some(NAMED_AGENT.to_string())));
        assert_eq!(history[2], (Some(NAMED_AGENT.to_string()), None));
    });
}

#[test]
fn the_schema_refuses_a_participant_id_of_neither_a_person_nor_an_agent() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        for participant in [
            "agent:0123",
            "agent-model:0123456789ABCDEF0123456789ABCDEF",
            "agent-catalog:0123456789abcdef0123456789abcdeg",
            "robot:0123456789abcdef0123456789abcdef",
        ] {
            let result = sqlx::query(
                "INSERT INTO project_task_people (task_id, role, participant_id, sync_key)
                 VALUES ('task-a', 'assignee', ?, 'k')",
            )
            .bind(participant)
            .execute(&pool)
            .await;
            assert!(result.is_err(), "{participant}");
        }
    });
}

#[test]
fn a_person_field_stores_agents_beside_members_and_outside_names() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;
        let person = person_of(2);
        let agent = |id: &str| ProjectCustomFieldPersonEntry::Agent {
            agent_id: id.to_string(),
        };

        let rows = crate::custom_fields::update_custom_field_value(
            &pool,
            person_value(
                "owner",
                None,
                vec![
                    agent(NAMED_AGENT),
                    member(&person),
                    agent(NAMED_AGENT),
                    outside("Dana"),
                ],
            ),
        )
        .await
        .unwrap();
        assert_eq!(
            rows.custom_field_values[0].person_entries,
            vec![agent(NAMED_AGENT), member(&person), outside("Dana")]
        );
        let stored: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT agent_id FROM project_custom_field_person_values ORDER BY ordinal",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(stored, vec![Some(NAMED_AGENT.to_string()), None, None]);

        let added = crate::custom_fields::added_person_entry_ids(
            &pool,
            &person_value(
                "owner",
                None,
                vec![agent(NAMED_AGENT), agent(LINE_AGENT), member(&person)],
            ),
        )
        .await
        .unwrap();
        assert_eq!(added, vec![LINE_AGENT.to_string()]);
        let bad = crate::custom_fields::update_custom_field_value(
            &pool,
            person_value("owner", None, vec![agent(&person)]),
        )
        .await;
        assert_eq!(bad.err().as_deref(), Some("agent_id must be an agent id"));
    });
}

#[test]
fn sharing_takes_off_the_agents_a_space_cannot_resolve_and_records_each_removal() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;
        insert_identity(&pool, 2).await;
        let person = person_of(2);
        let published =
            ganbaru_sync_contracts::chat_agents::published_agent_key(&person, NAMED_AGENT).unwrap();
        let agent = |id: &str| ProjectCustomFieldPersonEntry::Agent {
            agent_id: id.to_string(),
        };
        for (role, participant) in [
            (TaskPersonRole::Assignee, NAMED_AGENT),
            (TaskPersonRole::Assignee, person.as_str()),
            (TaskPersonRole::Assignee, published.as_str()),
            (TaskPersonRole::Reviewer, LINE_AGENT),
        ] {
            add_task_person(&pool, role, "task-a".to_string(), participant.to_string())
                .await
                .unwrap();
        }
        let entries = vec![
            agent(LINE_AGENT),
            member(&person),
            agent(&published),
            outside("Dana"),
        ];
        set_person_value(&pool, &person_value("owner", None, entries))
            .await
            .unwrap();

        let mut conn = pool.acquire().await.unwrap();
        let removed = crate::carry_agents_into_space(&mut conn, "project-a", &person, &[])
            .await
            .unwrap();
        assert_eq!(removed, 3);

        let left: Vec<(String, String)> = sqlx::query_as(
            "SELECT role, participant_id FROM project_task_people ORDER BY role, participant_id",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            left,
            vec![
                ("assignee".to_string(), published.clone()),
                ("assignee".to_string(), person.clone()),
            ]
        );
        let kept: Vec<StoredPersonEntry> = sqlx::query_as(
            "SELECT ordinal, person_id, agent_id, name FROM project_custom_field_person_values
             ORDER BY ordinal",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            kept,
            vec![
                (0, Some(person.clone()), None, None),
                (1, None, Some(published.clone()), None),
                (2, None, None, Some("Dana".to_string())),
            ]
        );
        let history: Vec<TaskChange> = sqlx::query_as(
            "SELECT field_name, old_value, new_value, actor_person_id
                 FROM project_task_change_events
                 WHERE task_id = 'task-a' AND new_value IS NULL
                    OR (field_name = 'custom_field:Owner' AND old_value IS NOT NULL)
                 ORDER BY rowid",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            history,
            vec![
                (
                    "assignees".to_string(),
                    Some(NAMED_AGENT.to_string()),
                    None,
                    Some(person.clone())
                ),
                (
                    "reviewers".to_string(),
                    Some(LINE_AGENT.to_string()),
                    None,
                    Some(person.clone())
                ),
                (
                    "custom_field:Owner".to_string(),
                    Some(format!("{LINE_AGENT}, {person}, {published}, Dana")),
                    Some(format!("{person}, {published}, Dana")),
                    Some(person.clone())
                ),
            ]
        );
        assert_eq!(
            crate::carry_agents_into_space(&mut conn, "project-a", &person, &[])
                .await
                .unwrap(),
            0
        );
    });
}

#[test]
fn sharing_publishes_the_chosen_agents_and_keeps_every_entry_naming_them() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        person_field(&pool).await;
        insert_identity(&pool, 2).await;
        let person = person_of(2);
        let published =
            ganbaru_sync_contracts::chat_agents::published_agent_key(&person, NAMED_AGENT).unwrap();
        let agent = |id: &str| ProjectCustomFieldPersonEntry::Agent {
            agent_id: id.to_string(),
        };
        for (role, participant) in [
            (TaskPersonRole::Assignee, NAMED_AGENT),
            (TaskPersonRole::Reviewer, NAMED_AGENT),
            (TaskPersonRole::Reviewer, LINE_AGENT),
        ] {
            add_task_person(&pool, role, "task-a".to_string(), participant.to_string())
                .await
                .unwrap();
        }
        let named_at: String = sqlx::query_scalar(
            "SELECT created_at FROM project_task_people
             WHERE role = 'assignee' AND participant_id = ?",
        )
        .bind(NAMED_AGENT)
        .fetch_one(&pool)
        .await
        .unwrap();
        let entries = vec![agent(NAMED_AGENT), outside("Dana"), agent(LINE_AGENT)];
        set_person_value(&pool, &person_value("owner", None, entries))
            .await
            .unwrap();
        let history_before: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM project_task_change_events")
                .fetch_one(&pool)
                .await
                .unwrap();

        let mut conn = pool.acquire().await.unwrap();
        let removed = crate::carry_agents_into_space(
            &mut conn,
            "project-a",
            &person,
            &[NAMED_AGENT.to_string()],
        )
        .await
        .unwrap();
        assert_eq!(
            removed, 2,
            "only the agent left out is taken off, once per entry"
        );

        let left: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT role, participant_id, created_at, sync_key FROM project_task_people
             ORDER BY role, participant_id",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(left.len(), 2, "{left:?}");
        for (role, participant, _, key) in &left {
            assert_eq!(participant, &published);
            assert_eq!(
                key,
                &crate::keys::task_person_key("task-a", role, &published).unwrap()
            );
        }
        assert_eq!(left[0].0, "assignee");
        assert_eq!(
            left[0].2, named_at,
            "the rename keeps when the agent was named"
        );
        let kept: Vec<(i64, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT ordinal, agent_id, name FROM project_custom_field_person_values
             ORDER BY ordinal",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            kept,
            vec![
                (0, Some(published.clone()), None),
                (1, None, Some("Dana".to_string())),
            ]
        );
        let history: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT field_name, old_value, new_value FROM project_task_change_events
             ORDER BY rowid LIMIT -1 OFFSET ?",
        )
        .bind(history_before)
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            history,
            vec![
                ("reviewers".to_string(), Some(LINE_AGENT.to_string()), None),
                (
                    "custom_field:Owner".to_string(),
                    Some(format!("{published}, Dana, {LINE_AGENT}")),
                    Some(format!("{published}, Dana")),
                ),
            ],
            "a published agent records nothing, since the task still names it"
        );
        assert_eq!(
            crate::carry_agents_into_space(
                &mut conn,
                "project-a",
                &person,
                &[NAMED_AGENT.to_string()]
            )
            .await
            .unwrap(),
            0
        );
    });
}
