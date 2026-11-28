//! Projects history with hostile writers: a task history row's key commits to the person who
//! records it, so a forged Create of another person's history row is held whether or not the
//! forger saw the row and whatever clock it claims, and a history row in a shared space names
//! its writer's person under that person's key.

use ganbaru_sync_contracts::{AccessLevel, ChangeAction, Content, Field, Hlc, creator_key};

use super::super::authorization::{seal_at, view};
use super::super::block_on;
use super::super::notes::CREATED;
use super::super::projects::{project_sql, task_sql};
use super::super::replica::{Replica, forge_changes, quoted, sealed_change};
use super::{SALT, deliver, member, receiver, seal, texts};
use crate::manifest::vault::projects::CHANGE_EVENTS_TABLE;
use crate::test_support;

/// Key prefix of task change events, as `ganbaru-projects` mints them.
const PREFIX: &str = "task-change";

/// Every history row, as new value and actor, by new value.
const EVENTS: &str = "SELECT coalesce(new_value, '') || ':' || coalesce(actor_person_id, '')
     FROM project_task_change_events ORDER BY new_value";

/// The key of a history row recorded by `person` with the unique part `unique`.
fn event_key(person: &str, unique: &str) -> String {
    creator_key(PREFIX, person, unique).unwrap().into_string()
}

/// SQL adding the history row `id` of task-a, renamed to `value` by `actor`.
fn history_sql(id: &str, value: &str, actor: Option<&str>) -> String {
    format!(
        "INSERT INTO project_task_change_events
             (id, task_id, event_type, field_name, old_value, new_value, actor_person_id,
              occurred_at)
         VALUES ({id}, 'task-a', 'updated', 'title', 'First', {value}, {actor}, {created});",
        id = quoted(id),
        value = quoted(value),
        actor = actor.map_or_else(|| "NULL".to_owned(), quoted),
        created = quoted(CREATED),
    )
}

/// The members and rows [`histories`] sets up.
struct Histories {
    anchor: Replica,
    alice_device: Replica,
    bob_device: Replica,
    alice: String,
    bob: String,
    /// Key of the history row Alice writes, sealed but not yet sent.
    event: String,
}

/// An anchor sharing the project with task-a, Alice's installation with her history row sealed
/// but not yet sent, and Bob's installation after his own history row.
async fn histories() -> Histories {
    let mut anchor = Replica::anchor(0, SALT).await;
    anchor
        .exec(&format!(
            "{}{}",
            project_sql(),
            task_sql("task-a", "First", 1)
        ))
        .await;
    seal(&mut anchor).await;
    let editing = AccessLevel::CanEdit.capabilities();
    let (alice, mut alice_device) = member(&mut anchor, 0xa1, 1, editing).await;
    let (bob, mut bob_device) = member(&mut anchor, 0xa2, 2, editing).await;
    let (alice, bob) = (
        alice.public_key().contact_id(),
        bob.public_key().contact_id(),
    );
    alice_device.pull(&mut anchor).await;
    bob_device.pull(&mut anchor).await;
    bob_device
        .exec(&history_sql(&event_key(&bob, "bob"), "Bob's", Some(&bob)))
        .await;
    assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
    anchor.pull(&mut bob_device).await;
    let event = event_key(&alice, "alice");
    alice_device
        .exec(&history_sql(&event, "Alice's", Some(&alice)))
        .await;
    assert_eq!(seal(&mut alice_device).await.denied_changes, 0);
    Histories {
        anchor,
        alice_device,
        bob_device,
        alice,
        bob,
        event,
    }
}

/// A forged Create of Alice's history row, in Bob's name, that leaves her creation out and is
/// backdated before it. The key commits to Alice, so every replica holds the forgery, whether it
/// arrives before or after the original, and converges on the row as written.
#[test]
fn an_unseen_forged_create_of_another_persons_history_row_leaves_it_as_written() {
    block_on(async {
        let Histories {
            mut anchor,
            mut alice_device,
            mut bob_device,
            alice,
            bob,
            event,
        } = histories().await;
        let mut early = receiver(&mut anchor, 3).await;
        let original = sealed_change(
            &mut alice_device,
            CHANGE_EVENTS_TABLE,
            &event,
            ChangeAction::Create,
        )
        .await;
        let forged = test_support::rewritten(
            anchor.engine.manifest().table(CHANGE_EVENTS_TABLE).unwrap(),
            original,
            &[
                ("actor_person_id", Field::Text(bob.clone())),
                ("new_value", Field::Text("forged".to_owned())),
            ],
        );
        let previous = bob_device.own_ops().await.pop().unwrap();
        let revision = view(&mut bob_device).await.revision;
        let operation = seal_at(
            &previous,
            &bob_device.identity.key,
            Content::Changes(vec![forged]),
            revision,
            Hlc::new(1, 0),
        );

        // The original first on the anchor, the forgery first on the early replica.
        anchor.pull(&mut alice_device).await;
        assert_eq!(deliver(&mut anchor, &operation).await, 1);
        assert_eq!(deliver(&mut early, &operation).await, 1);
        early.pull(&mut alice_device).await;
        let expected = vec![format!("Alice's:{alice}"), format!("Bob's:{bob}")];
        for replica in [&mut anchor, &mut early] {
            assert_eq!(texts(replica, EVENTS).await, expected);
        }
        assert_eq!(anchor.domain_dump().await, early.domain_dump().await);
    });
}

/// The same forgery sealed at the forger's own clock, after the original, is held too.
#[test]
fn a_plain_unseen_forged_create_of_another_persons_history_row_leaves_it_as_written() {
    block_on(async {
        let Histories {
            mut anchor,
            mut alice_device,
            mut bob_device,
            alice,
            bob,
            event,
        } = histories().await;
        let original = sealed_change(
            &mut alice_device,
            CHANGE_EVENTS_TABLE,
            &event,
            ChangeAction::Create,
        )
        .await;
        let forged = test_support::rewritten(
            anchor.engine.manifest().table(CHANGE_EVENTS_TABLE).unwrap(),
            original,
            &[
                ("actor_person_id", Field::Text(bob.clone())),
                ("new_value", Field::Text("forged".to_owned())),
            ],
        );
        let operation = forge_changes(&mut bob_device, vec![forged]).await;
        assert_eq!(deliver(&mut anchor, &operation).await, 1);
        anchor.pull(&mut alice_device).await;
        assert_eq!(
            texts(&mut anchor, EVENTS).await,
            vec![format!("Alice's:{alice}"), format!("Bob's:{bob}")]
        );
    });
}

/// A member's device never seals a history row under another person's key or naming another
/// actor, and a row with no actor or a plain key stays out of the shared space too: each is
/// denied at seal, and the anchor holds only the rows its writers' people recorded.
#[test]
fn a_history_row_seals_only_under_its_writers_key_and_name() {
    block_on(async {
        let Histories {
            mut anchor,
            mut bob_device,
            alice,
            bob,
            ..
        } = histories().await;
        let rows = [
            history_sql(&event_key(&alice, "planted"), "planted", Some(&bob)),
            history_sql(&event_key(&bob, "renamed"), "renamed", Some(&alice)),
            history_sql(&event_key(&bob, "nameless"), "nameless", None),
            history_sql("plain-key", "plain", Some(&bob)),
        ];
        for sql in &rows {
            bob_device.exec(sql).await;
            assert_eq!(seal(&mut bob_device).await.denied_changes, 1, "{sql}");
        }
        bob_device
            .exec(&history_sql(&event_key(&bob, "own"), "own", Some(&bob)))
            .await;
        assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
        anchor.pull(&mut bob_device).await;
        assert_eq!(
            texts(&mut anchor, EVENTS).await,
            vec![format!("Bob's:{bob}"), format!("own:{bob}")]
        );
    });
}
