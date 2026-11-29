//! A guest of one Chat channel: Alice shares a channel of her shared project further through a
//! child space that inherits the project's members, and Bob, who is not a member of the
//! project, joins the channel alone through the mailbox and checkpoint flow. Bob's vault holds
//! the channel and its conversation without a project and nothing else of the project, and
//! nothing he sends moves Alice's channel to another project or writes a project row.

use super::*;
use ganbaru_sync::manifest::vault::chat::{
    CHANNELS_TABLE, CONVERSATIONS_TABLE, channel_group, conversation_group,
};
use ganbaru_sync::manifest::vault::projects::{PROJECTS_TABLE, project_group};
use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Field, GroupId, GroupValue, RowKey, ScopeRoot, SpaceMembership,
    TableId, Value,
};

const CONVERSATION: &str = "conversation-design";
const CHANNEL: &str = "channel-design";
const OTHER_PROJECT: &str = "other";
const FOLDER: &str = "folder-project-only";
const FORGED_PROJECT: &str = "project-forged";

/// Alice with her shared project, a second project of her own, a channel of the shared project
/// with its conversation, and a notes folder of the shared project that only project members
/// hold.
async fn alice_with_channel(network: &Network, relay: &TestRelay) -> Inviter {
    let inviter = Inviter::new(network, relay).await;
    let alice = &inviter.alice;
    alice.device.add_project(OTHER_PROJECT, 1).await;
    sqlx::query(
        "INSERT INTO chat_conversations
             (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES (?1, 'shared', 'channel', ?3, ?3, ?3);
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES (?2, 'shared', ?1, 'design', ?3, ?3);
         INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES (?4, 'shared', ?4, ?3, ?3)",
    )
    .bind(CONVERSATION)
    .bind(CHANNEL)
    .bind(TIMESTAMP)
    .bind(FOLDER)
    .execute(&alice.device.pool)
    .await
    .expect("insert the channel");
    alice.device.pass().await;
    inviter
}

/// Alice founds a child of her shared project rooted at [`CHANNEL`] that inherits the
/// project's members, and returns an inviter for the child with the project's space.
async fn share_channel(inviter: Inviter) -> (Inviter, SpaceId) {
    let parent = inviter.space();
    let answer = inviter
        .alice
        .device
        .runtime
        .request_child_space(
            ScopeRoot {
                kind: ScopeKind::ChatChannel,
                key: RowKey::new(CHANNEL).expect("row key"),
            },
            inviter.space(),
            SpaceMembership::Inherit,
            ChildSpaces::released(),
        )
        .expect("request a channel space");
    inviter.alice.device.pass().await;
    let charter = answer
        .await
        .expect("founding answered")
        .expect("found the channel space");
    let child = Inviter {
        alice: inviter.alice,
        charter,
        scopes: ShareableScopes::for_tests(&[ScopeKind::ChatChannel]),
        relay: None,
    };
    (child, parent)
}

/// Bob joins the channel space through the invitation flow, without joining the project.
/// Returns the channel space inviter, Bob, and the project's space.
async fn join_channel(
    network: &Network,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> (Inviter, Person, SpaceId) {
    let (inviter, bob, parent, _) = join_channel_issued(network, relay, capabilities).await;
    (inviter, bob, parent)
}

/// [`join_channel`], also returning the invitation Bob joined through.
async fn join_channel_issued(
    network: &Network,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> (Inviter, Person, SpaceId, Issued) {
    let (inviter, parent) = share_channel(alice_with_channel(network, relay).await).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    let issued = enroll(&inviter, &mut bob, relay, capabilities).await;
    let id = issued.invitation.invitation.id;
    settle_until(&inviter.alice, &bob, "the channel join", || async {
        matches!(join_status(&bob, &id).await, JoinStatus::Joined { .. })
    })
    .await;
    settle_until(&inviter.alice, &bob, "the channel reaching Bob", || async {
        bob.device.count("chat_channels", CHANNEL).await == 1
    })
    .await;
    (inviter, bob, parent, issued)
}

async fn project_of(device: &Device, table: &'static str, id: &str) -> Option<String> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT project_id FROM {table} WHERE id = ?"
    )))
    .bind(id)
    .fetch_one(&device.pool)
    .await
    .expect("read the row's project")
}

async fn project_name(device: &Device, id: &str) -> String {
    sqlx::query_scalar("SELECT name FROM projects WHERE id = ?")
        .bind(id)
        .fetch_one(&device.pool)
        .await
        .expect("read the project name")
}

async fn channel_name(device: &Device) -> String {
    sqlx::query_scalar("SELECT name FROM chat_channels WHERE id = ?")
        .bind(CHANNEL)
        .fetch_one(&device.pool)
        .await
        .expect("read the channel name")
}

/// Runs a few passes on both devices, for writes that must never arrive.
async fn settle(alice: &Person, bob: &Person) {
    for _ in 0..3 {
        bob.device.pass().await;
        alice.device.pass().await;
    }
}

#[test]
fn a_channel_guest_holds_the_channel_without_its_project() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, parent) = join_channel(&network, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;

        assert_eq!(
            bob.device.count("chat_conversations", CONVERSATION).await,
            1
        );
        assert_eq!(
            project_of(&bob.device, "chat_channels", CHANNEL).await,
            None
        );
        assert_eq!(
            project_of(&bob.device, "chat_conversations", CONVERSATION).await,
            None
        );
        assert_eq!(channel_name(&bob.device).await, "design");
        for project in ["shared", OTHER_PROJECT] {
            assert_eq!(bob.device.count("projects", project).await, 0);
        }
        assert_eq!(bob.device.count("notes_folders", FOLDER).await, 0);
        assert!(
            !holds(&bob, parent).await,
            "Bob joins the channel, not the project"
        );

        // Alice's rows keep their project once Bob's device holds the channel without it.
        settle(alice, &bob).await;
        assert_eq!(
            project_of(&alice.device, "chat_channels", CHANNEL)
                .await
                .as_deref(),
            Some("shared")
        );
        assert_eq!(
            project_of(&alice.device, "chat_conversations", CONVERSATION)
                .await
                .as_deref(),
            Some("shared")
        );
    });
}

/// A guest who holds a project of their own with the id the shared channel names never sees the
/// channel filed under it: the channel's space neither descends from that project's space nor
/// shares its owner, so the reference shows as unavailable, and Bob's project stays as it was.
#[test]
fn a_channel_never_files_itself_under_a_project_of_another_space() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, _) = share_channel(alice_with_channel(&network, &relay).await).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        bob.device.add_project("shared", 0).await;
        bob.device.pass().await;
        let sealed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_rows WHERE table_id = ? AND row_key = 'shared'",
        )
        .bind(i64::from(PROJECTS_TABLE.0))
        .fetch_one(&bob.device.pool)
        .await
        .expect("read the project's sync state");
        assert_eq!(sealed, 1, "Bob's own project is published in his space");

        let issued = enroll(&inviter, &mut bob, &relay, Capabilities::COMMENT).await;
        let id = issued.invitation.invitation.id;
        let alice = &inviter.alice;
        settle_until(alice, &bob, "the channel join", || async {
            matches!(join_status(&bob, &id).await, JoinStatus::Joined { .. })
        })
        .await;
        settle_until(alice, &bob, "the channel reaching Bob", || async {
            bob.device.count("chat_channels", CHANNEL).await == 1
        })
        .await;
        settle(alice, &bob).await;

        assert_eq!(
            project_of(&bob.device, "chat_channels", CHANNEL).await,
            None,
            "the channel is not filed under Bob's project"
        );
        assert_eq!(
            project_of(&bob.device, "chat_conversations", CONVERSATION).await,
            None
        );
        assert_eq!(project_name(&bob.device, "shared").await, "shared");
        assert_eq!(
            project_of(&alice.device, "chat_channels", CHANNEL)
                .await
                .as_deref(),
            Some("shared"),
            "Alice's channel keeps her project"
        );
    });
}

/// The newest operation `writer` sealed in `space` on `device`.
async fn last_operation(
    device: &Device,
    space: SpaceId,
    writer: ganbaru_sync_contracts::WriterId,
) -> Vec<u8> {
    sqlx::query_scalar(
        "SELECT envelope FROM sync_ops WHERE space_id = ? AND writer_id = ?
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(space.as_bytes().as_slice())
    .bind(writer.as_bytes().as_slice())
    .fetch_one(&device.pool)
    .await
    .expect("read the writer's last operation")
}

/// A Write of one group of `row`.
fn group_write(table: TableId, row: &str, group: GroupId, fields: Vec<Field>) -> Change {
    Change {
        table,
        row: RowKey::new(row).expect("row key"),
        action: ChangeAction::Write,
        groups: vec![GroupValue::new(
            table,
            group,
            Value::new(fields).expect("the value fits"),
        )],
        replaced_by: None,
        cause: None,
    }
}

/// The Create of `id` in `table` that `device` sealed in any space.
async fn sealed_create(device: &Device, table: TableId, id: &str) -> Change {
    let envelopes: Vec<Vec<u8>> = sqlx::query_scalar("SELECT envelope FROM sync_ops ORDER BY seq")
        .fetch_all(&device.pool)
        .await
        .expect("read operations");
    envelopes
        .iter()
        .filter_map(|bytes| {
            ganbaru_sync_contracts::Envelope::decode(bytes)
                .ok()?
                .operation()
                .ok()
        })
        .filter_map(|operation| match operation.content {
            Content::Changes(changes) => Some(changes),
            _ => None,
        })
        .flatten()
        .find(|change| {
            change.table == table
                && change.row.as_str() == id
                && change.action == ChangeAction::Create
        })
        .expect("the sealed Create")
}

/// Bob's writer in the channel space seals `changes` after `chain`, the operation it forged
/// last, or else after his newest operation there. Alice's replica stores the operation and runs
/// a few passes. Returns the state the operation ends in on Alice's replica.
async fn forge(
    alice: &Person,
    bob: &Person,
    space: SpaceId,
    chain: &mut Option<Vec<u8>>,
    changes: Vec<Change>,
) -> String {
    let ctx = SpaceContext {
        space,
        person_key: alice.key().public_key(),
    };
    let engine = Engine::vault();
    let writer = {
        let mut state = bob.device.state.lock().await;
        state
            .spaces
            .states
            .get_mut(&space)
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's channel writer")
            .id()
    };
    let previous = match chain.take() {
        Some(previous) => previous,
        None => last_operation(&bob.device, space, writer).await,
    };
    let revision = {
        let mut conn = acquire(&bob.device.pool).await.expect("connection");
        engine
            .authorization(&mut conn, &ctx)
            .await
            .expect("authorization")
            .expect("the space has a log")
            .revision
    };
    let operation = {
        let mut state = bob.device.state.lock().await;
        let writer = state
            .spaces
            .states
            .get_mut(&space)
            .and_then(|space| space.writer.as_mut())
            .expect("Bob's channel writer");
        ganbaru_sync::test_support::seal_after(
            &previous,
            writer.local().key,
            Content::Changes(changes),
            revision,
            crate::now_ms().expect("clock"),
        )
    };
    {
        let mut conn = acquire(&alice.device.pool).await.expect("connection");
        let stored = engine
            .store(&mut conn, &ctx, &operation, crate::now_ms().expect("clock"))
            .await
            .expect("store the forged operation");
        assert!(
            matches!(stored, ganbaru_sync::StoreOutcome::Stored { .. }),
            "{stored:?}"
        );
    }
    for _ in 0..3 {
        alice.device.pass().await;
    }
    let state = sqlx::query_scalar("SELECT state FROM sync_ops WHERE envelope = ?")
        .bind(operation.as_slice())
        .fetch_one(&alice.device.pool)
        .await
        .expect("read the forged operation");
    *chain = Some(operation);
    state
}

/// Whether Alice's replica denied a write to `row` of `table` in `space`.
async fn denied(alice: &Person, space: SpaceId, table: TableId, row: &str) -> bool {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sync_denied_edits
         WHERE space_id = ? AND table_id = ? AND row_key = ?",
    )
    .bind(space.as_bytes().as_slice())
    .bind(i64::from(table.0))
    .bind(row)
    .fetch_one(&alice.device.pool)
    .await
    .expect("read denied edits");
    count > 0
}

/// Asserts Alice's channel and conversation still belong to the shared project.
async fn alice_keeps_the_project(alice: &Person) {
    assert_eq!(
        project_of(&alice.device, "chat_channels", CHANNEL)
            .await
            .as_deref(),
        Some("shared")
    );
    assert_eq!(
        project_of(&alice.device, "chat_conversations", CONVERSATION)
            .await
            .as_deref(),
        Some("shared")
    );
}

/// One write a modified client of the guest forges in the channel space.
#[derive(Clone, Debug)]
enum Forgery {
    /// Files the channel and its conversation under the project `Field`, or under none.
    Move(Field),
    /// Renames Alice's project.
    RenameProject,
    /// Creates a project row.
    CreateProject,
}

/// A guest who manages the channel cannot write project rows or move the channel. Alice holds
/// the first forged operation, so the project writes go first here and the moves first in the
/// full-access test, and each kind is judged once.
#[test]
fn a_channel_guest_cannot_move_the_channel_or_write_project_rows() {
    let managing = capabilities(&[Capabilities::MANAGE_CHANNELS, Capabilities::COMMENT]);
    block_on(move || {
        guest_cannot_move_the_channel(
            managing,
            vec![
                Forgery::RenameProject,
                Forgery::CreateProject,
                Forgery::Move(Field::Text(OTHER_PROJECT.to_owned())),
                Forgery::Move(Field::Null),
            ],
        )
    });
}

/// A guest with full access to the channel cannot move it either: only the owner moves a
/// channel between projects.
#[test]
fn a_full_access_channel_guest_cannot_move_the_channel_or_write_project_rows() {
    block_on(|| {
        guest_cannot_move_the_channel(
            Capabilities::ALL,
            vec![
                Forgery::Move(Field::Text(OTHER_PROJECT.to_owned())),
                Forgery::Move(Field::Null),
                Forgery::RenameProject,
                Forgery::CreateProject,
            ],
        )
    });
}

/// A modified client of a guest holding `granted` forges `forgeries` in order, each operation
/// continuing the one before: none of it lands on Alice's replica, while his honest rename
/// does.
async fn guest_cannot_move_the_channel(granted: Capabilities, forgeries: Vec<Forgery>) {
    let relay = start_relay().await;
    let network = Network::default();
    let (inviter, bob, parent) = join_channel(&network, &relay, granted).await;
    let alice = &inviter.alice;
    let space = inviter.space();

    // Bob's honest rename reaches Alice and leaves her channel in its project.
    sqlx::query("UPDATE chat_channels SET name = 'renamed', updated_at = ?2 WHERE id = ?1")
        .bind(CHANNEL)
        .bind("2026-01-02T00:00:00.000Z")
        .execute(&bob.device.pool)
        .await
        .expect("rename the channel");
    settle_until(alice, &bob, "Bob's rename reaching Alice", || async {
        channel_name(&alice.device).await == "renamed"
    })
    .await;
    alice_keeps_the_project(alice).await;

    // A local write cannot move the channel to another project.
    assert!(
        sqlx::query("UPDATE chat_channels SET project_id = ?2 WHERE id = ?1")
            .bind(CHANNEL)
            .bind(OTHER_PROJECT)
            .execute(&alice.device.pool)
            .await
            .is_err(),
        "a channel stays in its project"
    );

    // Once Alice holds a forged operation, the later ones wait behind it and never apply.
    let mut chain = None;
    let mut blocked = false;
    for forgery in forgeries {
        let (changes, table, row) = match &forgery {
            Forgery::Move(project) => (
                vec![
                    group_write(
                        CONVERSATIONS_TABLE,
                        CONVERSATION,
                        conversation_group::PROJECT,
                        vec![project.clone()],
                    ),
                    group_write(
                        CHANNELS_TABLE,
                        CHANNEL,
                        channel_group::PROJECT,
                        vec![project.clone()],
                    ),
                ],
                CHANNELS_TABLE,
                CHANNEL,
            ),
            Forgery::RenameProject => (
                vec![group_write(
                    PROJECTS_TABLE,
                    "shared",
                    project_group::NAME,
                    vec![Field::Text("Forged".to_owned())],
                )],
                PROJECTS_TABLE,
                "shared",
            ),
            Forgery::CreateProject => {
                let mut project = sealed_create(&alice.device, PROJECTS_TABLE, "shared").await;
                project.row = RowKey::new(FORGED_PROJECT).expect("row key");
                (vec![project], PROJECTS_TABLE, FORGED_PROJECT)
            }
        };
        let state = forge(alice, &bob, space, &mut chain, changes).await;
        assert!(
            refused(&state, blocked) || denied(alice, space, table, row).await,
            "Alice's replica neither holds nor denies {forgery:?}: {state}"
        );
        if !blocked {
            assert_eq!(state, "held", "the first forged operation is held");
        }
        blocked |= state == "held";
        alice_keeps_the_project(alice).await;
        assert_eq!(project_name(&alice.device, "shared").await, "shared");
        assert_eq!(alice.device.count("projects", FORGED_PROJECT).await, 0);
    }
    assert!(!holds(&bob, parent).await);
}

/// The Create of `id` in `table` that `device` sealed, filed under no project through the
/// `project` group.
async fn recreated_without_project(
    device: &Device,
    table: TableId,
    id: &str,
    project: GroupId,
) -> Change {
    let mut change = sealed_create(device, table, id).await;
    let group = change
        .groups
        .iter_mut()
        .find(|value| value.group == project)
        .expect("the Create writes the project");
    *group = GroupValue::new(
        table,
        project,
        Value::new(vec![Field::Null]).expect("the value fits"),
    );
    change
}

/// A modified client of a guest with full access recreates the channel and its conversation
/// under no project, with a later clock than Alice's: her replica keeps both in their project.
#[test]
fn a_full_access_channel_guest_cannot_take_the_channel_out_of_its_project_by_recreating_it() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = join_channel(&network, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let changes = vec![
            recreated_without_project(
                &alice.device,
                CONVERSATIONS_TABLE,
                CONVERSATION,
                conversation_group::PROJECT,
            )
            .await,
            recreated_without_project(
                &alice.device,
                CHANNELS_TABLE,
                CHANNEL,
                channel_group::PROJECT,
            )
            .await,
        ];
        let state = forge(alice, &bob, space, &mut None, changes).await;
        assert!(
            state == "held" || denied(alice, space, CHANNELS_TABLE, CHANNEL).await,
            "{state}"
        );
        alice_keeps_the_project(alice).await;
    });
}

/// Bob joins Alice's shared project itself with `capabilities` and holds its channel.
async fn join_project(
    network: &Network,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> (Inviter, Person) {
    let inviter = alice_with_channel(network, relay).await;
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    let issued = enroll(&inviter, &mut bob, relay, capabilities).await;
    let id = issued.invitation.invitation.id;
    settle_until(&inviter.alice, &bob, "the project join", || async {
        matches!(join_status(&bob, &id).await, JoinStatus::Joined { .. })
    })
    .await;
    settle_until(&inviter.alice, &bob, "the channel reaching Bob", || async {
        bob.device.count("chat_conversations", CONVERSATION).await == 1
    })
    .await;
    (inviter, bob)
}

/// A modified client of a member who manages the channels of Alice's shared project rewrites
/// the conversation's project inside the project space, to no project and to another of
/// Alice's projects: the project is fixed at creation for every writer, so her replica holds
/// the first forgery, the second waits behind it, and the conversation stays in its project.
#[test]
fn a_project_member_cannot_rewrite_the_project_of_a_conversation() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let managing = capabilities(&[Capabilities::MANAGE_CHANNELS, Capabilities::COMMENT]);
        let (inviter, bob) = join_project(&network, &relay, managing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let mut chain = None;
        let mut blocked = false;
        for project in [Field::Null, Field::Text(OTHER_PROJECT.to_owned())] {
            let changes = vec![group_write(
                CONVERSATIONS_TABLE,
                CONVERSATION,
                conversation_group::PROJECT,
                vec![project.clone()],
            )];
            let state = forge(alice, &bob, space, &mut chain, changes).await;
            assert!(refused(&state, blocked), "{project:?}: {state}");
            if !blocked {
                assert_eq!(state, "held", "the first forged operation is held");
            }
            blocked |= state == "held";
            alice_keeps_the_project(alice).await;
        }
    });
}

/// A second channel of the shared project, which only the project's members hold.
const OTHER_CHANNEL: &str = "channel-roadmap";
const OTHER_CONVERSATION: &str = "conversation-roadmap";

/// Alice posts a message in `conversation` under a key minted from `unique`, and returns the
/// message's item key.
async fn post(alice: &Person, conversation: &str, unique: &str) -> String {
    let person = alice.key().public_key().contact_id();
    let item = ganbaru_sync_contracts::creator_key("conversation-item", &person, unique)
        .expect("creator key")
        .into_string();
    let order_key = ganbaru_sync_contracts::OrderKey::rank(1)
        .expect("order key")
        .into_string();
    let statements = [
        "INSERT INTO chat_participants
             (id, participant_kind, display_name, avatar_data, created_at, updated_at)
         SELECT ?1, 'local_user', 'Alice', '{\"kind\":\"initials\"}', ?3, ?3
         WHERE ?2 IS NOT NULL AND ?4 IS NOT NULL AND ?5 IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM chat_participants WHERE id = ?1)",
        "INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         SELECT ?4, ?2, 'message', ?5, ?3 WHERE ?1 IS NOT NULL",
        "INSERT INTO chat_communication_messages
             (item_id, author_participant_id, created_at, author_label_snapshot)
         SELECT ?4, ?1, ?3, 'Alice' WHERE ?2 IS NOT NULL AND ?5 IS NOT NULL",
    ];
    let mut transaction = alice.device.pool.begin().await.expect("begin");
    for statement in statements {
        sqlx::query(statement)
            .bind(&person)
            .bind(conversation)
            .bind(TIMESTAMP)
            .bind(&item)
            .bind(&order_key)
            .execute(&mut *transaction)
            .await
            .expect("post the message");
    }
    transaction.commit().await.expect("commit");
    item
}

/// Whether `device` records `key` as a row of any space.
async fn row_anywhere(device: &Device, key: &str) -> bool {
    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_rows WHERE row_key = ?")
        .bind(key)
        .fetch_one(&device.pool)
        .await
        .expect("read sync rows");
    found > 0
}

/// A guest of one channel holds that channel alone: another channel of the same project, its
/// conversation, and its messages never reach him, while a message in his channel does. Once
/// Alice removes him from the channel space, nothing new reaches him and his device purges the
/// channel.
#[test]
fn a_channel_guest_holds_only_their_channel_and_removal_purges_it() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, parent, issued) =
            join_channel_issued(&network, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let id = issued.invitation.invitation.id;

        sqlx::query(
            "INSERT INTO chat_conversations
                 (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
             VALUES (?1, 'shared', 'channel', ?3, ?3, ?3);
             INSERT INTO chat_channels
                 (id, project_id, conversation_id, name, created_at, updated_at)
             VALUES (?2, 'shared', ?1, 'roadmap', ?3, ?3)",
        )
        .bind(OTHER_CONVERSATION)
        .bind(OTHER_CHANNEL)
        .bind(TIMESTAMP)
        .execute(&alice.device.pool)
        .await
        .expect("insert the other channel");
        let hidden = post(alice, OTHER_CONVERSATION, "roadmap").await;
        let shown = post(alice, CONVERSATION, "design").await;
        settle_until(
            alice,
            &bob,
            "the channel's message reaching Bob",
            || async { bob.device.count("chat_conversation_items", &shown).await == 1 },
        )
        .await;
        settle(alice, &bob).await;
        assert_eq!(bob.device.count("chat_channels", OTHER_CHANNEL).await, 0);
        assert_eq!(
            bob.device
                .count("chat_conversations", OTHER_CONVERSATION)
                .await,
            0
        );
        assert_eq!(
            bob.device.count("chat_conversation_items", &hidden).await,
            0
        );
        for key in [OTHER_CHANNEL, OTHER_CONVERSATION, hidden.as_str()] {
            assert!(!row_anywhere(&bob.device, key).await, "{key}");
        }
        let names: Vec<String> = sqlx::query_scalar("SELECT name FROM chat_channels")
            .fetch_all(&bob.device.pool)
            .await
            .expect("read channel names");
        assert_eq!(names, vec!["design".to_owned()]);
        assert!(!holds(&bob, parent).await);

        // Alice removes Bob from the channel space; a later message never reaches him.
        let device = alice.device_key();
        let remove = sign_device_proposal(
            &Proposal {
                space,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonRemove(PersonRemove {
                    person_key: bob.key().public_key(),
                }),
            },
            &device,
        )
        .expect("sign person removal");
        alice.sequence(remove).await;
        assert!(!alice.access(space, &bob.key().public_key()).await.member);
        let after = post(alice, CONVERSATION, "after").await;
        alice.device.pass().await;
        let removed_at = network.dials().len();
        let mut purged = false;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
            let dials = network.dials_by(&bob.device, removed_at);
            assert_eq!(
                dials.iter().map(Dial::ops).sum::<usize>(),
                0,
                "Alice's listener sent the removed guest operations"
            );
            assert_eq!(bob.device.count("chat_conversation_items", &after).await, 0);
            if !holds(&bob, space).await {
                purged = true;
                break;
            }
        }
        assert!(purged, "Bob never purged the channel space");
        assert_eq!(
            join_status(&bob, &id).await,
            JoinStatus::Ended(JoinEnd::Removed)
        );
        settle(alice, &bob).await;
        for (table, key) in [
            ("chat_channels", CHANNEL),
            ("chat_conversations", CONVERSATION),
            ("chat_conversation_items", shown.as_str()),
            ("chat_conversation_items", after.as_str()),
        ] {
            assert_eq!(bob.device.count(table, key).await, 0, "{table} {key}");
        }
        let files = bob.device.host.sync_files(BOB_VAULT).expect("sync files");
        assert!(
            !files
                .stored_spaces()
                .expect("stored spaces")
                .contains(&space)
        );
        assert!(holds(&bob, SpaceId::personal(BOB_VAULT)).await);
        // Alice keeps her channel.
        assert_eq!(alice.device.count("chat_channels", CHANNEL).await, 1);
    });
}

/// How many operations in `space` stay held on `device`.
async fn held_operations(device: &Device, space: SpaceId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops WHERE space_id = ? AND state = 'held'")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&device.pool)
        .await
        .expect("read held operations")
}

/// Alice deletes the project that holds the shared channel: the channel and its conversation
/// go with it on her replica, and the deletion reaches the guest through the channel space, so
/// Bob's vault drops them too and neither replica holds an operation of the space.
#[test]
fn deleting_the_project_of_a_shared_channel_ends_it_for_the_guest() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _) = join_channel(&network, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let space = inviter.space();

        ganbaru_projects::project_commands::delete_project(&alice.device.pool, "shared".to_owned())
            .await
            .expect("delete the project");
        assert_eq!(alice.device.count("chat_channels", CHANNEL).await, 0);
        assert_eq!(
            alice.device.count("chat_conversations", CONVERSATION).await,
            0
        );
        settle_until(alice, &bob, "the deletion reaching Bob", || async {
            bob.device.count("chat_channels", CHANNEL).await == 0
        })
        .await;
        settle(alice, &bob).await;
        assert_eq!(
            bob.device.count("chat_conversations", CONVERSATION).await,
            0
        );
        assert_eq!(held_operations(&alice.device, space).await, 0);
        assert_eq!(held_operations(&bob.device, space).await, 0);
    });
}
