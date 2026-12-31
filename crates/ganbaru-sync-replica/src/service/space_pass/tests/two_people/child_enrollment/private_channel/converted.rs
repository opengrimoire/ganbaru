//! A channel the whole project reads made private: the people who stay keep every message it
//! holds, whoever wrote it, and the people left out lose the channel and learn nothing written
//! after the change.

use super::super::relay::{bob_asks, grants, joined_over_relay, through_mailboxes};
use super::*;
use crate::service::ChildEnrollAnswer;

/// `author` writes the message `unique` in the conversation of `rows`, and returns its id.
pub(super) async fn write_message(author: &Person, rows: &PrivateRows, unique: &str) -> String {
    let person = author.key().public_key().contact_id();
    let item = creator_key("conversation-item", &person, unique)
        .expect("item key")
        .into_string();
    let mut transaction = author.device.pool.begin().await.expect("begin");
    sqlx::query(
        "INSERT OR IGNORE INTO chat_participants
             (id, participant_kind, display_name, avatar_data, created_at, updated_at)
         VALUES (?1, 'local_user', 'Someone', '{\"kind\":\"initials\"}', ?2, ?2)",
    )
    .bind(&person)
    .bind(TIMESTAMP)
    .execute(&mut *transaction)
    .await
    .expect("insert the author");
    sqlx::query(
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         SELECT ?1, ?2, 'message', ?3, ?4",
    )
    .bind(&item)
    .bind(&rows.conversation)
    .bind(OrderKey::rank(2).expect("order key").into_string())
    .bind(TIMESTAMP)
    .execute(&mut *transaction)
    .await
    .expect("insert the item");
    sqlx::query(
        "INSERT INTO chat_communication_messages
             (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES (?, ?, ?, 'Someone')",
    )
    .bind(&item)
    .bind(&person)
    .bind(TIMESTAMP)
    .execute(&mut *transaction)
    .await
    .expect("insert the message");
    transaction.commit().await.expect("commit the message");
    item
}

/// Records on Alice's device that `person` waits to be admitted to the conversation of `rows`,
/// as the command that makes a channel private does before it founds the space.
async fn wait_to_admit(alice: &Person, rows: &PrivateRows, person: &Person) {
    sqlx::query(
        "INSERT INTO collaboration_private_admissions (conversation_id, person_key, created_at_ms)
         VALUES (?, ?, ?)",
    )
    .bind(&rows.conversation)
    .bind(person.key().public_key().to_text())
    .bind(now_ms())
    .execute(&alice.device.pool)
    .await
    .expect("keep the person waiting");
}

/// Whether `person` holds the channel of `rows`, its conversation, and exactly `messages` of
/// its messages.
pub(super) fn reads_exactly<'a>(
    person: &'a Person,
    rows: &'a PrivateRows,
    messages: &[&str],
) -> impl Future<Output = bool> + use<'a> {
    let mut wanted: Vec<String> = messages.iter().map(ToString::to_string).collect();
    wanted.sort();
    async move {
        let mut held: Vec<String> =
            sqlx::query_scalar("SELECT id FROM chat_conversation_items WHERE conversation_id = ?")
                .bind(&rows.conversation)
                .fetch_all(&person.device.pool)
                .await
                .expect("read the conversation's items");
        held.sort();
        held == wanted
            && person.device.count("chat_channels", &rows.channel).await == 1
            && person
                .device
                .count("chat_conversations", &rows.conversation)
                .await
                == 1
    }
}

/// Whether `person` holds no row of the channel of `rows`.
pub(super) async fn reads_nothing(person: &Person, rows: &PrivateRows) -> bool {
    let items: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM chat_conversation_items WHERE conversation_id = ?",
    )
    .bind(&rows.conversation)
    .fetch_one(&person.device.pool)
    .await
    .expect("count the conversation's items");
    items == 0
        && person.device.count("chat_channels", &rows.channel).await == 0
        && person
            .device
            .count("chat_conversations", &rows.conversation)
            .await
            == 0
}

#[test]
fn a_channel_made_private_stays_whole_for_who_stays_and_leaves_who_is_left_out() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let mut carol = Person::new(&network, &relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
        join(&inviter, &mut carol, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let rows = PrivateRows::of(alice, Held::Channel);
        create_open(alice, &rows).await;
        settle_until(alice, &bob, "the open channel reaching Bob", || {
            reads_exactly(&bob, &rows, &[&rows.item])
        })
        .await;
        settle_until(alice, &carol, "the open channel reaching Carol", || {
            reads_exactly(&carol, &rows, &[&rows.item])
        })
        .await;
        let from_bob = write_message(&bob, &rows, "from-bob").await;
        settle_until(alice, &bob, "Bob's message reaching Alice", || {
            reads_exactly(alice, &rows, &[&rows.item, &from_bob])
        })
        .await;
        let from_carol = write_message(&carol, &rows, "from-carol").await;
        let open = [rows.item.as_str(), &from_bob, &from_carol];
        settle_until(
            alice,
            &carol,
            "the open messages reaching Carol",
            || async {
                reads_exactly(alice, &rows, &open).await
                    && reads_exactly(&carol, &rows, &open).await
            },
        )
        .await;
        settle_until(alice, &bob, "every open message reaching Bob", || {
            reads_exactly(&bob, &rows, &open)
        })
        .await;

        wait_to_admit(alice, &rows, &bob).await;
        let target = found_private(&inviter, &rows).await;
        let child = target.0;
        settle_until(alice, &carol, "the channel leaving Carol", || {
            reads_nothing(&carol, &rows)
        })
        .await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert!(
            reads_exactly(&bob, &rows, &open).await,
            "a person the anchor still admits keeps the channel meanwhile"
        );
        assert!(!holds(&bob, child).await);
        assert!(reads_exactly(alice, &rows, &open).await);
        assert_parent_log_hides_the_people(&carol, inviter.space(), child, &rows, &[&bob, &carol])
            .await;

        admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
        settle_until(alice, &bob, "Bob enrolled in the channel", || async {
            child_enrolls(alice, child, bob.id()).await && !joining(&bob, child).await
        })
        .await;
        let hidden = write_message(alice, &rows, "after-private").await;
        let reply = write_message(&bob, &rows, "reply-private").await;
        let private = [rows.item.as_str(), &from_bob, &from_carol, &hidden, &reply];
        settle_until(alice, &bob, "the private messages", || async {
            reads_exactly(&bob, &rows, &private).await
                && reads_exactly(alice, &rows, &private).await
        })
        .await;

        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            alice.device.pass().await;
        }
        assert!(reads_nothing(&carol, &rows).await);
        assert!(!holds(&carol, child).await);
        assert_eq!(operations_of(&carol.device, child).await, 0);
        for secret in [&hidden, &reply] {
            assert_eq!(
                columns_holding(&carol.device, secret).await,
                Vec::<String>::new(),
                "nothing written after the change reaches a person left out"
            );
        }

        // Carol's admission later brings back the whole channel, the open messages from the
        // project's log and the private ones from the channel's own.
        admit_bob(alice, &carol, target, Capabilities::COMMENT).await;
        settle_until(alice, &carol, "the channel coming back to Carol", || {
            reads_exactly(&carol, &rows, &private)
        })
        .await;
    });
}

/// Over the relay alone, Bob keeps the channel while Alice's device waits to admit him, loses it
/// once her answer says that the channel does not list him, and gets it back when she adds him.
#[test]
fn a_channel_made_private_leaves_a_person_who_only_reaches_the_relay() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (mut inviter, mut bob, _) = joined_over_relay(&network, &relay).await;
        let rows = PrivateRows::of(&inviter.alice, Held::Channel);
        create_open(&inviter.alice, &rows).await;
        let open = [rows.item.as_str()];
        settle_until(
            &inviter.alice,
            &bob,
            "the open channel reaching Bob",
            || reads_exactly(&bob, &rows, &open),
        )
        .await;

        wait_to_admit(&inviter.alice, &rows, &bob).await;
        let target = found_private(&inviter, &rows).await;
        let child = target.0;
        let waiting = bob_asks(&inviter.alice, &bob, child).await;
        let unanswered = through_mailboxes(&mut inviter.alice, &mut bob, &waiting.request).await;
        assert!(unanswered.is_none(), "a waiting admission answers nothing");
        bob.device.pass().await;
        assert!(reads_exactly(&bob, &rows, &open).await);

        sqlx::query("DELETE FROM collaboration_private_admissions")
            .execute(&inviter.alice.device.pool)
            .await
            .expect("give up the admission");
        let unlisted = bob_asks(&inviter.alice, &bob, child).await;
        let refused = through_mailboxes(&mut inviter.alice, &mut bob, &unlisted.request).await;
        assert!(matches!(refused, Some(ChildEnrollAnswer::NotListed(_))));
        assert!(reads_exactly(&bob, &rows, &open).await);
        bob.device.pass().await;
        assert!(reads_nothing(&bob, &rows).await);
        assert!(!holds(&bob, child).await);

        admit_bob(&inviter.alice, &bob, target, Capabilities::COMMENT).await;
        let listed = bob_asks(&inviter.alice, &bob, child).await;
        let granted = through_mailboxes(&mut inviter.alice, &mut bob, &listed.request).await;
        assert!(grants(granted.as_ref()));
        settle_until(
            &inviter.alice,
            &bob,
            "the channel coming back to Bob",
            || reads_exactly(&bob, &rows, &open),
        )
        .await;
    });
}
