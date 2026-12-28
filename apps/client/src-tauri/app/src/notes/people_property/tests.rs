//! Who People cells may name, by home: a personal page, a shared page, and a page inside a
//! shared project, with former entries kept and new ones checked.

use super::*;
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_notes::models::{
    NoteDataSourceSchemaUpdate, NoteDatabaseCreate, NotePageCreate, NoteParent,
};
use serde_json::json;

const CREATED: &str = "2027-01-01T00:00:00.000Z";
const PROJECT: &str = "people-project";
const PAGE: &str = "00000000-0000-4000-8000-000000000001";
const PAGE_BLOCK: &str = "00000000-0000-4000-8000-000000000002";
const DATABASE: &str = "00000000-0000-4000-8000-000000000003";
const DS: &str = "00000000-0000-4000-8000-000000000004";
const VIEW: &str = "00000000-0000-4000-8000-000000000005";
const ROW: &str = "00000000-0000-4000-8000-000000000006";
const ROW_BLOCK: &str = "00000000-0000-4000-8000-000000000007";

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

fn local_agent_id(seed: u8) -> String {
    format!("agent:{}", format!("{seed:02x}").repeat(16))
}

fn published_agent_id(owner: u8, seed: u8) -> String {
    ganbaru_sync_contracts::chat_agents::published_agent_key(
        &person(owner).contact_id(),
        &local_agent_id(seed),
    )
    .unwrap()
}

async fn insert_identity(pool: &SqlitePool, who: u8) {
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at) VALUES (1, ?, ?)",
    )
    .bind(person(who).to_text())
    .bind(CREATED)
    .execute(pool)
    .await
    .unwrap();
}

/// A shared space whose members are this person (1), an active member (2), and a removed
/// member (3), with the agents persons 2 and 3 published into it.
async fn insert_shared_space(pool: &SqlitePool, kind: &str, root: &str) -> SpaceId {
    for (id, parent) in [(space(1), None), (space(2), Some(space(1)))] {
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
        .bind(parent.map(|parent: SpaceId| parent.as_bytes().to_vec()))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(kind)
    .bind(root)
    .bind(space(2).as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    for (who, removed) in [(1, None), (2, None), (3, Some(2))] {
        sqlx::query(
            "INSERT INTO sync_people
                (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
                 admitted_revision, removed_revision)
             VALUES (?, ?, 0, 0, NULL, 1, ?)",
        )
        .bind(space(2).as_bytes().as_slice())
        .bind(person(who).as_bytes().as_slice())
        .bind(removed)
        .execute(pool)
        .await
        .unwrap();
    }
    for owner in [2, 3] {
        sqlx::query(
            "INSERT INTO collaboration_space_agents
               (space_id, person_id, agent_id, name, hue, provider_label, sync_key)
             VALUES (?, ?, ?, 'Helper', 120, 'Codex', ?)",
        )
        .bind(space(2).to_hex())
        .bind(person(owner).contact_id())
        .bind(published_agent_id(owner, 5))
        .bind(format!("space-agent:{owner}"))
        .execute(pool)
        .await
        .unwrap();
    }
    space(2)
}

async fn insert_local_agent(pool: &SqlitePool, seed: u8, archived: bool) {
    sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, archived_at, created_at, updated_at)
         VALUES (?, 'ai_agent', 'Builder', ?, ?, ?)",
    )
    .bind(local_agent_id(seed))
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

/// The page [`PAGE`] holding a database with data source [`DS`], a People property `owner`, and
/// the row [`ROW`].
async fn people_database(pool: &SqlitePool, project_id: Option<&str>) {
    ganbaru_notes::writes::create_page(
        pool,
        NotePageCreate {
            id: PAGE.to_string(),
            title: "Page".to_string(),
            parent: NoteParent::Workspace { workspace: true },
            folder_id: None,
            project_id: project_id.map(str::to_string),
            first_block_id: PAGE_BLOCK.to_string(),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .unwrap();
    ganbaru_notes::databases::create_database(
        pool,
        NoteDatabaseCreate {
            id: DATABASE.to_string(),
            data_source_id: DS.to_string(),
            view_id: VIEW.to_string(),
            title: "Tasks".to_string(),
            parent: Some(NoteParent::PageId {
                page_id: PAGE.to_string(),
            }),
            after_block_id: Some(PAGE_BLOCK.to_string()),
            replace_block_id: None,
            icon: None,
            cover: None,
        },
    )
    .await
    .unwrap();
    ganbaru_notes::data_sources::schema::update_data_source_schema(
        pool,
        DS,
        None,
        None,
        NoteDataSourceSchemaUpdate {
            properties: json!({
                "Name": { "id": "title", "name": "Name", "type": "title", "title": {} },
                "Owner": { "id": "owner", "name": "Owner", "type": "people", "people": {} }
            }),
        },
    )
    .await
    .unwrap();
    ganbaru_notes::data_sources::rows::create_data_source_row_page(
        pool,
        DS,
        ganbaru_notes::models::NoteDataSourceRowPageCreate {
            id: ROW.to_string(),
            title: "Row".to_string(),
            first_block_id: ROW_BLOCK.to_string(),
            properties: None,
        },
    )
    .await
    .unwrap();
}

async fn store_owner(pool: &SqlitePool, ds: &str, value: Value) {
    ganbaru_notes::data_sources::layouts::table::update_data_source_row_property(
        pool,
        ds,
        ROW,
        ganbaru_notes::models::NoteDataSourceRowPropertyUpdate {
            property_id: "owner".to_string(),
            value,
        },
    )
    .await
    .unwrap();
}

async fn name(pool: &SqlitePool, ds: &str, ids: &[String]) -> Result<(), String> {
    let value = Value::Array(ids.iter().map(|id| json!({ "id": id })).collect());
    require_nameable(pool, ds, ROW, "owner", &value).await
}

async fn offered_agents(pool: &SqlitePool, ds: &str) -> Vec<String> {
    let home = people_home(pool, ds).await.unwrap();
    candidate_agents(pool, &home)
        .await
        .unwrap()
        .into_iter()
        .map(|agent| agent.participant_id)
        .collect()
}

#[tokio::test]
async fn a_personal_page_names_this_person_and_their_agents_that_are_not_archived() {
    let pool = migrated_memory_pool().await;
    insert_identity(&pool, 1).await;
    insert_local_agent(&pool, 1, false).await;
    insert_local_agent(&pool, 2, true).await;
    people_database(&pool, None).await;

    assert_eq!(offered_agents(&pool, DS).await, vec![local_agent_id(1)]);
    name(&pool, DS, &[person(1).contact_id(), local_agent_id(1)])
        .await
        .unwrap();
    for refused in [person(2).contact_id(), local_agent_id(2), local_agent_id(9)] {
        assert_eq!(
            name(&pool, DS, std::slice::from_ref(&refused)).await,
            Err(NOT_NAMEABLE.to_string()),
            "{refused}"
        );
    }
    // Outside names are free text and need no check.
    require_nameable(&pool, DS, ROW, "owner", &json!([{ "name": "Carl" }]))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_shared_page_names_its_active_members_and_the_agents_published_to_it() {
    let pool = migrated_memory_pool().await;
    insert_identity(&pool, 1).await;
    insert_local_agent(&pool, 1, false).await;
    people_database(&pool, None).await;
    insert_shared_space(&pool, "notes_page", PAGE).await;

    assert_eq!(
        offered_agents(&pool, DS).await,
        vec![published_agent_id(2, 5)]
    );
    name(
        &pool,
        DS,
        &[
            person(1).contact_id(),
            person(2).contact_id(),
            published_agent_id(2, 5),
        ],
    )
    .await
    .unwrap();
    for refused in [
        person(3).contact_id(),
        local_agent_id(1),
        published_agent_id(3, 5),
    ] {
        assert_eq!(
            name(&pool, DS, std::slice::from_ref(&refused)).await,
            Err(NOT_NAMEABLE.to_string()),
            "{refused}"
        );
    }
}

#[tokio::test]
async fn a_page_inside_a_project_names_from_the_project_and_its_agents() {
    let pool = migrated_memory_pool().await;
    insert_identity(&pool, 1).await;
    insert_local_agent(&pool, 1, false).await;
    sqlx::query("INSERT INTO projects (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
        .bind(PROJECT)
        .bind(PROJECT)
        .bind(CREATED)
        .bind(CREATED)
        .execute(&pool)
        .await
        .unwrap();
    people_database(&pool, Some(PROJECT)).await;
    insert_shared_space(&pool, "project", PROJECT).await;
    sqlx::query(
        "INSERT INTO project_agents (project_id, agent_id, sync_key) VALUES (?1, ?2, 'roster')",
    )
    .bind(PROJECT)
    .bind(published_agent_id(2, 5))
    .execute(&pool)
    .await
    .unwrap();

    let home = people_home(&pool, DS).await.unwrap();
    assert_eq!(
        home,
        PeopleHome {
            space: Some(space(2)),
            project_id: Some(PROJECT.to_string()),
        }
    );
    assert_eq!(
        offered_agents(&pool, DS).await,
        vec![published_agent_id(2, 5)]
    );
    name(
        &pool,
        DS,
        &[person(2).contact_id(), published_agent_id(2, 5)],
    )
    .await
    .unwrap();
    for refused in [local_agent_id(1), published_agent_id(3, 5)] {
        assert_eq!(
            name(&pool, DS, &[refused]).await,
            Err(NOT_NAMEABLE.to_string())
        );
    }
}

#[tokio::test]
async fn an_edit_keeps_former_entries_and_lists_former_agents_as_unavailable() {
    let pool = migrated_memory_pool().await;
    insert_identity(&pool, 1).await;
    people_database(&pool, None).await;
    store_owner(
        &pool,
        DS,
        json!([{ "id": person(3).contact_id() }, { "id": published_agent_id(3, 5) }]),
    )
    .await;
    insert_shared_space(&pool, "notes_page", PAGE).await;

    name(
        &pool,
        DS,
        &[
            person(3).contact_id(),
            published_agent_id(3, 5),
            person(2).contact_id(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(referenced_in_data_source(&pool, DS).await.unwrap().len(), 2);
    let offered = candidate_agents(&pool, &people_home(&pool, DS).await.unwrap())
        .await
        .unwrap();
    assert!(
        offered
            .iter()
            .all(|agent| agent.participant_id != published_agent_id(3, 5))
    );
}

#[tokio::test]
async fn a_new_row_names_only_people_the_database_can_name() {
    let pool = migrated_memory_pool().await;
    insert_identity(&pool, 1).await;
    people_database(&pool, None).await;
    let allowed = json!({ "Owner": [{ "id": person(1).contact_id() }, { "name": "Carl" }] });
    require_nameable_new_row(&pool, DS, Some(&allowed))
        .await
        .unwrap();
    let refused = json!({ "Owner": [{ "id": person(2).contact_id() }] });
    assert_eq!(
        require_nameable_new_row(&pool, DS, Some(&refused)).await,
        Err(NOT_NAMEABLE.to_string())
    );
    require_nameable_new_row(&pool, DS, None).await.unwrap();
}
