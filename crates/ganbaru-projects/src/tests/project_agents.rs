use super::*;
use crate::agents::{
    AgentCarry, add_project_agent, carry_project_agents, list_project_agents, project_has_agent,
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
fn carrying_keeps_publishes_and_drops_agents_as_the_rule_says() {
    block_on(async {
        let pool = migrated_memory_pool().await;
        insert_project_graph_fixture(&pool).await;
        let other_person = "person:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        add_project_agent(&pool, "project-a", AGENT, Some(other_person))
            .await
            .unwrap();
        for agent in [OTHER_AGENT, PUBLISHED] {
            add_project_agent(&pool, "project-a", agent, None)
                .await
                .unwrap();
        }
        let mut connection = pool.acquire().await.unwrap();
        let added_at = list_project_agents(&mut connection, "project-a")
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.agent_id == AGENT)
            .unwrap()
            .added_at;
        let renamed =
            ganbaru_sync_contracts::chat_agents::published_agent_key(PERSON, AGENT).unwrap();

        let dropped = carry_project_agents(&mut connection, "project-a", PERSON, |agent| {
            if agent.starts_with("agent-of:") {
                AgentCarry::Keep
            } else if agent == AGENT {
                AgentCarry::Publish(renamed.clone())
            } else {
                AgentCarry::Drop
            }
        })
        .await
        .unwrap();

        assert_eq!(dropped, [OTHER_AGENT]);
        let mut roster = list_project_agents(&mut connection, "project-a")
            .await
            .unwrap();
        roster.sort_by(|a, b| a.agent_id.cmp(&b.agent_id));
        assert_eq!(roster.len(), 2);
        assert_eq!(roster[0].agent_id, PUBLISHED);
        assert_eq!(
            roster[0].added_by_person_id.as_deref(),
            Some(PERSON),
            "a row nobody was recorded adding takes the sharer"
        );
        assert_eq!(roster[1].agent_id, renamed);
        assert_eq!(roster[1].added_by_person_id.as_deref(), Some(other_person));
        assert_eq!(
            roster[1].added_at, added_at,
            "the rename keeps when it was added"
        );
        let key: String = sqlx::query_scalar(
            "SELECT sync_key FROM project_agents WHERE project_id = 'project-a' AND agent_id = ?",
        )
        .bind(&renamed)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(key, project_agent_key("project-a", &renamed).unwrap());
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
