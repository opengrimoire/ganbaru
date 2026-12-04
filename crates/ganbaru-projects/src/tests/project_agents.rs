use super::*;
use crate::agents::{
    add_project_agent, drop_project_agents, list_project_agents, project_has_agent,
    remove_project_agent,
};
use crate::keys::project_agent_key;

const AGENT: &str = "agent:0123456789abcdef0123456789abcdef";
const OTHER_AGENT: &str = "agent-model:0123456789abcdef0123456789abcdef";
const PUBLISHED: &str =
    "agent-of:0123456789abcdef0123456789abcdef:fedcba9876543210fedcba9876543210";
const PERSON: &str = "person:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn adding_an_agent_lists_it_once_with_who_added_it_and_its_key() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        assert!(
            add_project_agent(&pool, "project-a", AGENT, Some(PERSON))
                .await
                .unwrap()
        );
        assert!(
            !add_project_agent(&pool, "project-a", AGENT, None)
                .await
                .unwrap()
        );

        let mut connection = pool.acquire().await.unwrap();
        let roster = list_project_agents(&mut connection, "project-a")
            .await
            .unwrap();
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].agent_id, AGENT);
        assert_eq!(roster[0].added_by_person_id.as_deref(), Some(PERSON));
        assert!(
            project_has_agent(&mut connection, "project-a", AGENT)
                .await
                .unwrap()
        );
        assert!(
            !project_has_agent(&mut connection, "project-a", OTHER_AGENT)
                .await
                .unwrap()
        );
        let key: String = sqlx::query_scalar("SELECT sync_key FROM project_agents")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(key, project_agent_key("project-a", AGENT).unwrap());
    });
}

#[test]
fn adding_refuses_a_missing_project_a_person_id_or_a_bad_adder() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;

        let missing = add_project_agent(&pool, "project-z", AGENT, None).await;
        assert_eq!(missing.unwrap_err(), "project not found");
        assert!(
            add_project_agent(&pool, "project-a", PERSON, None)
                .await
                .is_err()
        );
        assert!(
            add_project_agent(&pool, "project-a", AGENT, Some(AGENT))
                .await
                .is_err()
        );
        assert!(add_project_agent(&pool, " ", AGENT, None).await.is_err());
        let mut connection = pool.acquire().await.unwrap();
        assert!(
            list_project_agents(&mut connection, "project-a")
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn removing_an_agent_reports_whether_it_was_on_the_roster() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        add_project_agent(&pool, "project-a", AGENT, None)
            .await
            .unwrap();

        let mut connection = pool.acquire().await.unwrap();
        assert!(
            remove_project_agent(&mut connection, "project-a", AGENT)
                .await
                .unwrap()
        );
        assert!(
            !remove_project_agent(&mut connection, "project-a", AGENT)
                .await
                .unwrap()
        );
        assert!(
            list_project_agents(&mut connection, "project-a")
                .await
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn dropping_keeps_only_the_agents_the_rule_accepts() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        for agent in [AGENT, OTHER_AGENT, PUBLISHED] {
            add_project_agent(&pool, "project-a", agent, None)
                .await
                .unwrap();
        }

        let mut connection = pool.acquire().await.unwrap();
        let mut dropped = drop_project_agents(&mut connection, "project-a", |agent| {
            agent.starts_with("agent-of:")
        })
        .await
        .unwrap();
        dropped.sort();
        assert_eq!(dropped, [OTHER_AGENT, AGENT]);
        let roster = list_project_agents(&mut connection, "project-a")
            .await
            .unwrap();
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].agent_id, PUBLISHED);
    });
}

#[test]
fn deleting_a_project_empties_its_roster() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        add_project_agent(&pool, "project-a", AGENT, None)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projects WHERE id = 'project-a'")
            .execute(&pool)
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM project_agents")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    });
}
