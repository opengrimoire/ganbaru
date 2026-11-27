//! Projects history with hostile writers: a task history row keeps a random key that commits to
//! no one, so these tests pin what a forged Create of another person's history row does when the
//! forger did not see the row, at its own clock and backdated.

use ganbaru_sync_contracts::{AccessLevel, ChangeAction, Content, Field, Hlc};

use super::super::authorization::{seal_at, view};
use super::super::block_on;
use super::super::notes::CREATED;
use super::super::projects::{project_sql, task_sql};
use super::super::replica::{Replica, forge_changes, quoted, sealed_change};
use super::{SALT, deliver, member, receiver, seal, texts};
use crate::manifest::vault::projects::CHANGE_EVENTS_TABLE;
use crate::test_support;

/// The history row Alice writes.
const EVENT: &str = "event-alice";

/// Every history row, as key, new value, and actor.
const EVENTS: &str = "SELECT id || ':' || coalesce(new_value, '') || ':' ||
            coalesce(actor_person_id, '')
     FROM project_task_change_events ORDER BY id";

/// SQL adding the history row `id` of task-a, renamed to `value` by `actor`.
fn history_sql(id: &str, value: &str, actor: &str) -> String {
    format!(
        "INSERT INTO project_task_change_events
             (id, task_id, event_type, field_name, old_value, new_value, actor_person_id,
              occurred_at)
         VALUES ({id}, 'task-a', 'updated', 'title', 'First', {value}, {actor}, {created});",
        id = quoted(id),
        value = quoted(value),
        actor = quoted(actor),
        created = quoted(CREATED),
    )
}

/// An anchor sharing the project with task-a, Alice's installation with her history row
/// [`EVENT`] sealed but not yet sent, and Bob's installation after his own history row.
async fn histories() -> (Replica, Replica, Replica, String, String) {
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
        .exec(&history_sql("event-bob", "Bob's", &bob))
        .await;
    assert_eq!(seal(&mut bob_device).await.denied_changes, 0);
    anchor.pull(&mut bob_device).await;
    alice_device
        .exec(&history_sql(EVENT, "Alice's", &alice))
        .await;
    assert_eq!(seal(&mut alice_device).await.denied_changes, 0);
    (anchor, alice_device, bob_device, alice, bob)
}

/// A forged Create of Alice's history row, in Bob's name, that leaves her creation out and is
/// backdated before it. The table keeps random keys, so no key rule refuses it and the merge of
/// two creations of one row keeps the earlier clock, which the forger chooses. This pins the
/// outcome that a creator-bound key would give.
#[test]
#[ignore = "project_task_change_events keeps random keys, so a backdated unseen forged Create \
            of another person's history row replaces it on every replica"]
fn an_unseen_forged_create_of_another_persons_history_row_leaves_it_as_written() {
    block_on(async {
        let (mut anchor, mut alice_device, mut bob_device, alice, bob) = histories().await;
        let mut early = receiver(&mut anchor, 3).await;
        let original = sealed_change(
            &mut alice_device,
            CHANGE_EVENTS_TABLE,
            EVENT,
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
        deliver(&mut anchor, &operation).await;
        deliver(&mut early, &operation).await;
        early.pull(&mut alice_device).await;
        let expected = vec![
            format!("event-alice:Alice's:{alice}"),
            format!("event-bob:Bob's:{bob}"),
        ];
        for replica in [&mut anchor, &mut early] {
            assert_eq!(texts(replica, EVENTS).await, expected);
        }
        assert_eq!(anchor.domain_dump().await, early.domain_dump().await);
    });
}

/// The same forgery sealed at the forger's own clock, after the original: the earlier creation
/// keeps the row, so only a backdated forgery takes it.
#[test]
fn a_plain_unseen_forged_create_of_another_persons_history_row_leaves_it_as_written() {
    block_on(async {
        let (mut anchor, mut alice_device, mut bob_device, alice, bob) = histories().await;
        let original = sealed_change(
            &mut alice_device,
            CHANGE_EVENTS_TABLE,
            EVENT,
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
        deliver(&mut anchor, &operation).await;
        anchor.pull(&mut alice_device).await;
        assert_eq!(
            texts(&mut anchor, EVENTS).await,
            vec![
                format!("event-alice:Alice's:{alice}"),
                format!("event-bob:Bob's:{bob}"),
            ]
        );
    });
}
