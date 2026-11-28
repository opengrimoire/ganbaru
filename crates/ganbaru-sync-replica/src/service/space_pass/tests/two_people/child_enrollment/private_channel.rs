//! A private channel of a shared project: Alice creates a channel held back from the project's
//! space under a key that commits to her, founds a child space for it with its own member list,
//! and a project member she does not list receives nothing of it, not the channel, its
//! conversation, membership, or message, until she admits him to the child.

use super::*;
use ganbaru_sync_contracts::{OrderKey, RowKey, creator_key, derived_key};

/// The unique part of the private channel's key.
const UNIQUE: &str = "private";

/// The keys of the private channel's rows, minted by Alice.
struct PrivateRows {
    channel: String,
    conversation: String,
    item: String,
    person: String,
}

impl PrivateRows {
    fn of(alice: &Person) -> Self {
        let person = alice.key().public_key().contact_id();
        let minted = |prefix: &str| {
            creator_key(prefix, &person, UNIQUE)
                .expect("creator key")
                .into_string()
        };
        Self {
            channel: minted("channel"),
            conversation: minted("conversation"),
            item: minted("conversation-item"),
            person,
        }
    }

    fn root(&self) -> ScopeRoot {
        ScopeRoot {
            kind: ScopeKind::ChatChannel,
            key: RowKey::new(self.channel.as_str()).expect("row key"),
        }
    }
}

/// Alice inserts the private channel with its conversation, her membership, and a message, and
/// holds the channel back in the same transaction.
async fn create_held_channel(alice: &Person, rows: &PrivateRows) {
    let membership = derived_key(
        "conversation-membership",
        &[&rows.conversation, &rows.person],
    )
    .expect("membership key");
    let order_key = OrderKey::rank(1).expect("order key").into_string();
    let mut transaction = alice.device.pool.begin().await.expect("begin");
    let statements = [
        "INSERT INTO chat_participants
             (id, participant_kind, display_name, avatar_data, created_at, updated_at)
         SELECT ?1, 'local_user', 'Alice', '{\"kind\":\"initials\"}', ?3, ?3
         WHERE ?2 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL
           AND ?7 IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM chat_participants WHERE id = ?1)",
        "INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         SELECT ?2, 'shared', 'channel', ?3, ?3, ?3
         WHERE ?1 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL
           AND ?7 IS NOT NULL",
        "INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         SELECT ?4, 'shared', ?2, 'secret-plans', ?3, ?3
         WHERE ?1 IS NOT NULL AND ?5 IS NOT NULL AND ?6 IS NOT NULL AND ?7 IS NOT NULL",
        "INSERT INTO chat_conversation_memberships
             (conversation_id, participant_id, sync_key, membership_role, created_at, updated_at)
         SELECT ?2, ?1, ?5, 'owner', ?3, ?3
         WHERE ?4 IS NOT NULL AND ?6 IS NOT NULL AND ?7 IS NOT NULL",
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         SELECT ?6, ?2, 'message', ?7, ?3
         WHERE ?1 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL",
        "INSERT INTO chat_communication_messages
             (item_id, author_participant_id, created_at, author_label_snapshot)
         SELECT ?6, ?1, ?3, 'Alice'
         WHERE ?2 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL AND ?7 IS NOT NULL",
    ];
    for (index, statement) in statements.into_iter().enumerate() {
        sqlx::query(statement)
            .bind(&rows.person)
            .bind(&rows.conversation)
            .bind(TIMESTAMP)
            .bind(&rows.channel)
            .bind(membership.as_str())
            .bind(&rows.item)
            .bind(&order_key)
            .execute(&mut *transaction)
            .await
            .unwrap_or_else(|error| panic!("insert private channel row {index}: {error}"));
    }
    Engine::vault()
        .hold_root(
            &mut transaction,
            &rows.root(),
            u64::try_from(now_ms()).expect("clock"),
        )
        .await
        .expect("hold the channel");
    transaction.commit().await.expect("commit");
}

/// Alice founds the child of her shared project rooted at the held channel, with its own
/// member list, through the founding path the app takes.
async fn found_private(inviter: &Inviter, rows: &PrivateRows) -> (SpaceId, Digest32) {
    let alice = &inviter.alice;
    let answer = alice
        .device
        .runtime
        .request_child_space(
            rows.root(),
            inviter.space(),
            SpaceMembership::Explicit,
            ChildSpaces::released(),
        )
        .expect("request a private channel space");
    alice.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("found the private channel space");
    (charter.charter.space, charter.hash())
}

/// Whether Alice's merge state records any of `keys` as a row of `space`.
async fn rows_in(device: &Device, space: SpaceId, keys: &[&str]) -> bool {
    for key in keys {
        let found: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sync_rows WHERE space_id = ? AND row_key = ?")
                .bind(space.as_bytes().as_slice())
                .bind(*key)
                .fetch_one(&device.pool)
                .await
                .expect("read sync rows");
        if found > 0 {
            return true;
        }
    }
    false
}

/// A held channel founded as a restricted child lands in its own space, never in the project's,
/// and a project member the child does not list receives none of its rows. Once Alice admits
/// him, his device enrolls through the project and the channel's rows reach him.
#[test]
#[ignore = "rows a bind releases from a hold wait for an unrelated capture before they seal, a known gap in docs/algorithms/sync/spaces.md"]
fn a_private_channel_reaches_only_the_members_it_lists() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = joined_with_folder(&network, &relay).await;
        let alice = &inviter.alice;
        let rows = PrivateRows::of(alice);
        create_held_channel(alice, &rows).await;
        // Passes before the founding keep the held rows out of the project's space.
        for _ in 0..2 {
            alice.device.pass().await;
            bob.device.pass().await;
        }
        let keys = [
            rows.channel.as_str(),
            rows.conversation.as_str(),
            rows.item.as_str(),
        ];
        assert!(!rows_in(&alice.device, inviter.space(), &keys).await);

        let target = found_private(&inviter, &rows).await;
        let child = target.0;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        {
            let mut conn = acquire(&alice.device.pool).await.expect("connection");
            let engine = Engine::vault();
            assert_eq!(
                engine
                    .root_home(&mut conn, &rows.root())
                    .await
                    .expect("root home"),
                Some(child)
            );
            assert!(
                !engine
                    .root_held(&mut conn, &rows.root())
                    .await
                    .expect("root held"),
                "the bind releases the hold"
            );
        }
        assert!(rows_in(&alice.device, child, &keys).await);
        assert!(!rows_in(&alice.device, inviter.space(), &keys).await);
        assert!(!holds(&bob, child).await);
        assert!(!stores(&bob, child), "Bob keeps no files of the child");
        assert!(!rows_in(&bob.device, inviter.space(), &keys).await);
        assert_eq!(bob.device.count("chat_channels", &rows.channel).await, 0);
        assert_eq!(
            bob.device
                .count("chat_conversations", &rows.conversation)
                .await,
            0
        );
        assert_eq!(
            bob.device
                .count("chat_conversation_items", &rows.item)
                .await,
            0
        );

        admit_bob(alice, &bob, target, Capabilities::COMMENT).await;
        settle_until(alice, &bob, "the private channel reaching Bob", || async {
            child_enrolls(alice, child, BOB).await
                && !joining(&bob, child).await
                && bob.device.count("chat_channels", &rows.channel).await == 1
                && bob
                    .device
                    .count("chat_conversation_items", &rows.item)
                    .await
                    == 1
        })
        .await;
    });
}
