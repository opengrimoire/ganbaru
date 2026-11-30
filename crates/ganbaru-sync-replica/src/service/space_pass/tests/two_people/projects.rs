//! Three people in one shared project: Alice owns it, Bob edits tasks, and Carol may only
//! comment. Every task write of the two who may write reaches the other two, and a task Carol
//! adds on her own device never leaves it. A reminder, a withheld value, never reaches the
//! others: the seal empties it, on its writer's device too.

use super::*;

const CAROL: &str = "device-carol";
const CAROL_VAULT: &str = "vault-carol";
const CAROL_SEED: [u8; 32] = [23; 32];

/// Runs passes on every device, the joined ones first since they dial Alice, until `done`
/// holds.
async fn settle_all<F, Fut>(alice: &Person, joined: &[&Person], what: &str, done: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..SETTLE_ROUNDS {
        for person in joined {
            person.device.pass().await;
        }
        alice.device.pass().await;
        if done().await {
            return;
        }
    }
    panic!("{what} never happened");
}

async fn title(person: &Person, task: &str) -> Option<String> {
    sqlx::query_scalar("SELECT title FROM project_tasks WHERE id = ?")
        .bind(task)
        .fetch_optional(&person.device.pool)
        .await
        .expect("read task title")
}

async fn due_reminder(person: &Person, task: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT due_reminder_minutes FROM project_tasks WHERE id = ?")
        .bind(task)
        .fetch_one(&person.device.pool)
        .await
        .expect("read task reminder")
}

/// How many task edits the seal of `person` denied for `task`.
async fn denied_task_edits(person: &Person, task: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_denied_edits WHERE table_id = ? AND row_key = ?")
        .bind(i64::from(
            ganbaru_sync::manifest::vault::projects::TASKS_TABLE.0,
        ))
        .bind(task)
        .fetch_one(&person.device.pool)
        .await
        .expect("read denied edits")
}

#[test]
fn three_people_converge_on_a_shared_projects_tasks_within_their_access() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let mut carol = Person::new(&network, &relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        join(&inviter, &mut carol, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        assert!(holds(&bob, space).await && holds(&carol, space).await);
        let everyone = [&bob, &carol];

        // Alice's task reaches both, while the reminder she set on it stays withheld: a shared
        // seal carries it empty and empties it on her device.
        alice.device.add_task("shared", "task-alice", 0).await;
        sqlx::query(
            "UPDATE project_tasks SET due_date = '2027-01-20', due_reminder_minutes = 30
             WHERE id = 'task-alice'",
        )
        .execute(&alice.device.pool)
        .await
        .expect("set Alice's reminder");
        settle_all(alice, &everyone, "Alice's task reaching both", || async {
            bob.device.count("project_tasks", "task-alice").await == 1
                && carol.device.count("project_tasks", "task-alice").await == 1
        })
        .await;
        assert_eq!(due_reminder(&bob, "task-alice").await, None);
        assert_eq!(due_reminder(&carol, "task-alice").await, None);
        assert_eq!(due_reminder(alice, "task-alice").await, None);

        // Bob's new task and his edit of Alice's reach Carol through the anchor.
        bob.device.add_task("shared", "task-bob", 1).await;
        sqlx::query("UPDATE project_tasks SET title = 'Edited by Bob' WHERE id = 'task-alice'")
            .execute(&bob.device.pool)
            .await
            .expect("edit Alice's task");
        settle_all(alice, &everyone, "Bob's writes reaching both", || async {
            alice.device.count("project_tasks", "task-bob").await == 1
                && carol.device.count("project_tasks", "task-bob").await == 1
                && title(alice, "task-alice").await.as_deref() == Some("Edited by Bob")
                && title(&carol, "task-alice").await.as_deref() == Some("Edited by Bob")
        })
        .await;

        // A task Carol adds without `edit_tasks` stays on her device: her seal denies it and no
        // other replica ever receives it, while Alice's later task still reaches her.
        carol.device.add_task("shared", "task-carol", 2).await;
        alice.device.add_task("shared", "task-later", 3).await;
        settle_all(
            alice,
            &everyone,
            "Carol's seal denying her task",
            || async {
                denied_task_edits(&carol, "task-carol").await == 1
                    && bob.device.count("project_tasks", "task-later").await == 1
                    && carol.device.count("project_tasks", "task-later").await == 1
            },
        )
        .await;
        for _ in 0..2 {
            carol.device.pass().await;
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert_eq!(alice.device.count("project_tasks", "task-carol").await, 0);
        assert_eq!(bob.device.count("project_tasks", "task-carol").await, 0);
        assert_eq!(carol.device.count("project_tasks", "task-carol").await, 1);
    });
}
