//! The kept base: an open channel its project's owner makes private takes along every row that
//! people and their agents wrote in it, as each writer signed it. The people who stay read and
//! edit it as before, nobody takes over a row it kept, a device left out drops the rows and
//! receives nothing more, and a person who joins later ends with the same rows and versions as
//! one who never left.
//!
//! Every test runs three levels: the founder's personal space, a project shared with Ana and
//! Bob, who each have a vault of their own, and the private channel inside the project.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    Capabilities, ChangeAction, ChildSpace, EncryptionKeyPair, Entry, Proposal, RowKey, ScopeKind,
    ScopeRoot, SpaceId, SpaceMembership, sign_proposal,
};

use super::block_on;
use super::checkpoint::{builder, certified, confirm};
use super::people::{admit, device_named, guest, propose_in_child};
use super::projects::{CREATED, PROJECT, project_sql};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_admin, anchor_device_key, committed, device_key,
    forge_change, owner_id, person, quoted, rank, sealed_change,
};
use super::seal_firewall::{Shared, row_space};
use super::write_rules::{CONVERSATION, conversation_sql, deliver, participant_sql};
use crate::manifest::vault::chat;
use crate::{CheckpointImport, HistoryBoundary, Joiner, SealReport, SyncError};
use ganbaru_sync_contracts::chat_agents::published_agent_key;

/// The channel of [`conversation_sql`].
const CHANNEL: &str = "channel-shared";
const LOCAL_AGENT: &str = "agent:0123456789abcdef0123456789abcdef";
const DIAGRAM: &str = "3333333333333333333333333333333333333333333333333333333333333333";

/// The text of every message revision here, by revision.
const MESSAGES: &str = "SELECT id || '=' || normalized_markdown
     FROM chat_communication_message_revisions ORDER BY id";

/// A person of the project on a vault of their own.
struct Member {
    replica: Replica,
    holder: PersonKeyPair,
    label: String,
    seed: u8,
}

impl Member {
    async fn new(index: usize, salt: u64, seed: u8) -> Self {
        let holder = guest(seed);
        Self {
            replica: Replica::with_space(index, salt, &format!("vault-{seed}"), guest(seed)).await,
            holder,
            label: format!("desktop-{seed}"),
            seed,
        }
    }

    fn id(&self) -> String {
        self.holder.public_key().contact_id()
    }

    /// A writer of the member's device that no other space has.
    fn writer(&self, space: SpaceId) -> Identity {
        let mut seed = [self.seed; 32];
        seed[..16].copy_from_slice(space.as_bytes().as_slice().get(..16).unwrap());
        Identity::new(
            seed,
            &device_key(&self.holder, 0),
            &device_named(&self.label),
            None,
        )
    }
}

/// The project shared with Ana and Bob, on every device of it.
struct World {
    founder: Replica,
    project: Shared,
    ana: Member,
    bob: Member,
}

fn channel_root() -> ScopeRoot {
    ScopeRoot {
        kind: ScopeKind::ChatChannel,
        key: RowKey::new(CHANNEL).unwrap(),
    }
}

/// The published id of the agent of the person `person`.
fn agent_of(person: &str) -> String {
    published_agent_key(person, LOCAL_AGENT).unwrap()
}

/// SQL posting message `item` by participant `author` at position `order` of the conversation.
fn post_sql(item: &str, author: &str, kind: &str, order: u32) -> String {
    format!(
        "{participant}
         INSERT INTO chat_conversation_items (id, conversation_id, item_kind, order_key, created_at)
         VALUES ({item}, {conversation}, 'message', {order_key}, {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ({item}, {author}, {created}, 'Someone');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ({revision}, {item}, 'Written', {created});
         UPDATE chat_communication_messages SET current_revision_id = {revision}
         WHERE item_id = {item};",
        participant = participant_sql(author, kind),
        item = quoted(item),
        conversation = quoted(CONVERSATION),
        order_key = quoted(&rank(order)),
        author = quoted(author),
        revision = quoted(&format!("{item}:0")),
        created = quoted(CREATED),
    )
}

/// SQL attaching the image with digest `digest` to the message `item`.
fn attach_sql(item: &str, digest: &str) -> String {
    format!(
        "INSERT INTO chat_communication_attachment_references
            (message_revision_id, ordinal, attachment_id, working_folder_id, kind,
             original_display_name, mime_type, byte_size, sha256)
         VALUES ('{item}:0', 0, 'attachment:{item}', 'folder-a', 'image', 'diagram.png',
             'image/png', 4096, '{digest}');"
    )
}

/// Runs `sql` and seals it in the space the replica acts in, expecting that every change may be
/// sealed. The other spaces seal first, since a message waits for its author's participant row,
/// which is personal.
async fn write(replica: &mut Replica, sql: &str) -> SealReport {
    replica.exec(sql).await;
    let space = replica.ctx.space;
    for other in replica.spaces().into_iter().filter(|held| *held != space) {
        replica.enter(other);
        replica.seal().await.unwrap();
    }
    replica.enter(space);
    let report = replica.seal().await.unwrap();
    assert!(report.invalid_rows.is_empty(), "{report:?}");
    assert_eq!(report.denied_changes, 0, "{report:?}");
    assert!(report.changes > 0, "{report:?}");
    assert_eq!(report.other_space_rows, 0, "{report:?}");
    report
}

/// Admits `member` and its device to `shared`, returning the key its checkpoints seal to.
async fn admit_member(
    founder: &mut Replica,
    shared: &mut Shared,
    member: &Member,
    capabilities: Capabilities,
) -> EncryptionKeyPair {
    let encryption = EncryptionKeyPair::generate().unwrap();
    for (signer, entry) in [
        (
            anchor_device_key(&person()),
            admit(&member.holder.public_key(), capabilities, None),
        ),
        (
            device_key(&member.holder, 0),
            certified(&member.holder, &member.label, 0, &encryption),
        ),
    ] {
        propose_in_child(founder, shared, &signer, entry)
            .await
            .unwrap();
    }
    encryption
}

/// Imports a checkpoint of `shared` that the founder builds now on the device of `member`.
async fn import(
    founder: &mut Replica,
    shared: &Shared,
    member: &mut Member,
    encryption: &EncryptionKeyPair,
) -> Result<CheckpointImport, SyncError> {
    let bytes = founder
        .engine
        .build_checkpoint(
            &mut founder.conn,
            &shared.ctx,
            HistoryBoundary::Full,
            builder(ANCHOR_DEVICE_ID, &anchor_device_key(&person())),
            &encryption.public_key(),
        )
        .await
        .unwrap();
    let replica = &mut member.replica;
    replica
        .engine
        .import_checkpoint(
            &mut replica.conn,
            &bytes,
            encryption,
            &shared.charter,
            Joiner {
                device_id: &device_named(&member.label),
                device_key: &device_key(&member.holder, 0).public_key(),
            },
            replica.now_ms,
        )
        .await
}

/// Admits `member` to `shared` and joins it there from a checkpoint.
async fn join(
    founder: &mut Replica,
    shared: &mut Shared,
    member: &mut Member,
    capabilities: Capabilities,
) {
    let encryption = admit_member(founder, shared, member, capabilities).await;
    let imported = import(founder, shared, member, &encryption).await.unwrap();
    let writer = member.writer(shared.ctx.space);
    member.replica.hold(imported.ctx, writer);
    member.replica.enter(shared.ctx.space);
    confirm(&mut member.replica, shared.ctx.space).await;
}

/// Stores what `from` holds of `space` on `to` and applies it there.
async fn pull(to: &mut Replica, from: &mut Replica, space: SpaceId) {
    let (home, from_home) = (to.ctx.space, from.ctx.space);
    to.enter(space);
    from.enter(space);
    to.pull(from).await;
    to.enter(home);
    from.enter(from_home);
}

/// The states of the operations a replica refuses to apply, whether for what they say or because
/// their writer's log ends before them.
const HELD: &str = "SELECT state FROM sync_ops WHERE state = 'held'";

/// The texts `sql` selects.
async fn texts(replica: &mut Replica, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql)
        .fetch_all(&mut replica.conn)
        .await
        .unwrap()
}

/// Every row of `space` with its state, then each creation and register version of it.
async fn merge_state(replica: &mut Replica, space: SpaceId) -> Vec<(i64, String, String)> {
    sqlx::query_as(
        "SELECT table_id, row_key, 'row ' || state || ' ' || conflict_mask || ' ' || recovery
            || ' ' || creation_pending
         FROM sync_rows WHERE space_id = ?1
         UNION ALL
         SELECT v.table_id, v.row_key, 'version ' || v.group_id || ' ' || hex(v.writer_id) || ' '
            || v.seq || ' ' || v.clock || ' ' || hex(v.value_hash)
         FROM sync_register_versions v JOIN sync_rows r USING (table_id, row_key)
         WHERE r.space_id = ?1
         UNION ALL
         SELECT c.table_id, c.row_key, 'creation ' || hex(c.writer_id) || ' ' || c.seq
         FROM sync_row_creations c JOIN sync_rows r USING (table_id, row_key)
         WHERE r.space_id = ?1
         ORDER BY 1, 2, 3",
    )
    .bind(space.as_bytes().as_slice())
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// How many rows of the channel are here, in any space: the channel, its conversation, and
/// what the conversation holds.
async fn channel_rows(replica: &mut Replica) -> i64 {
    replica
        .count(
            "SELECT (SELECT count(*) FROM chat_channels)
                + (SELECT count(*) FROM chat_conversations)
                + (SELECT count(*) FROM chat_conversation_items)
                + (SELECT count(*) FROM chat_communication_messages)
                + (SELECT count(*) FROM chat_communication_message_revisions)",
        )
        .await
}

/// A replica's operations of `space`.
async fn operations(replica: &mut Replica, space: SpaceId) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sync_ops WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

impl World {
    /// The project with one channel, in which the founder, Ana, Ana's agent, and Bob have
    /// written. Everyone holds everything.
    async fn new(salt: u64) -> Self {
        let mut founder = Replica::anchor(0, salt).await;
        let mut project = Shared::found(&mut founder, PROJECT, 0x10).await;
        let space = project.ctx.space;
        project.root(&mut founder, PROJECT, "active").await;
        founder
            .exec(&format!("{}{}", project_sql(), conversation_sql()))
            .await;
        assert!(founder.seal().await.unwrap().invalid_rows.is_empty());
        founder.hold(
            project.ctx.clone(),
            Identity::new(
                [0x12; 32],
                &anchor_device_key(&person()),
                ANCHOR_DEVICE_ID,
                None,
            ),
        );
        founder.enter(space);
        let owner = owner_id();
        write(
            &mut founder,
            &post_sql(&committed("item-owner", &owner), &owner, "human", 1),
        )
        .await;
        let mut ana = Member::new(1, salt, 0xa1).await;
        let mut bob = Member::new(2, salt, 0xb1).await;
        for member in [&mut ana, &mut bob] {
            join(&mut founder, &mut project, member, Capabilities::ALL).await;
        }
        let (ana_id, bob_id) = (ana.id(), bob.id());
        let first = committed("item-ana", &ana_id);
        write(
            &mut ana.replica,
            &format!(
                "{}{}",
                post_sql(&first, &ana_id, "human", 2),
                attach_sql(&first, DIAGRAM)
            ),
        )
        .await;
        write(
            &mut ana.replica,
            &post_sql(
                &committed("item-agent", &ana_id),
                &agent_of(&ana_id),
                "ai_agent",
                3,
            ),
        )
        .await;
        write(
            &mut bob.replica,
            &post_sql(&committed("item-bob", &bob_id), &bob_id, "human", 4),
        )
        .await;
        let mut world = Self {
            founder,
            project,
            ana,
            bob,
        };
        world.settle_project().await;
        assert_eq!(texts(&mut world.founder, MESSAGES).await.len(), 4);
        world
    }

    /// Everyone receives everything of the project.
    async fn settle_project(&mut self) {
        let space = self.project.ctx.space;
        for member in [&mut self.ana, &mut self.bob] {
            pull(&mut self.founder, &mut member.replica, space).await;
        }
        for member in [&mut self.ana, &mut self.bob] {
            pull(&mut member.replica, &mut self.founder, space).await;
        }
    }

    /// The founder makes the channel private and seals into it whatever the bind leaves to
    /// seal, returning its space. Nobody else has heard of it.
    async fn make_private(&mut self) -> Shared {
        let founder = &mut self.founder;
        founder.enter(self.project.ctx.space);
        let channel = Shared::found_root(founder, channel_root(), 0x20).await;
        let admin = anchor_admin(&person());
        let bind = sign_proposal(
            &Proposal {
                space: self.project.ctx.space,
                charter: self.project.charter,
                author: admin.public_key(),
                created_at_ms: i64::try_from(founder.now_ms).unwrap(),
                entry: Entry::ChildSpace(ChildSpace {
                    charter_digest: channel.charter,
                    space: channel.ctx.space,
                    root: channel_root(),
                    membership: SpaceMembership::Explicit,
                }),
            },
            &admin,
        )
        .unwrap();
        founder
            .engine
            .sequence_proposal(
                &mut founder.conn,
                &self.project.ctx,
                &bind,
                [9; 32],
                &mut self.project.anchor.local(),
                founder.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
        founder.apply_all().await.unwrap();
        founder.hold(
            channel.ctx.clone(),
            Identity::new(
                [0x22; 32],
                &anchor_device_key(&person()),
                ANCHOR_DEVICE_ID,
                None,
            ),
        );
        founder.enter(channel.ctx.space);
        let baseline = founder.seal().await.unwrap();
        assert!(baseline.invalid_rows.is_empty(), "{baseline:?}");
        assert_eq!(baseline.changes, 0, "the channel restates nothing");
        channel
    }

    /// Drops the channel from Bob's device, as when its anchor says he is not in it.
    async fn leave_out_bob(&mut self, channel: &Shared) {
        pull(
            &mut self.bob.replica,
            &mut self.founder,
            self.project.ctx.space,
        )
        .await;
        drop_channel(&mut self.bob.replica, channel.ctx.space).await;
    }
}

async fn drop_channel(replica: &mut Replica, channel: SpaceId) {
    replica
        .engine
        .drop_kept_base(&mut replica.conn, channel)
        .await
        .unwrap()
        .expect("the device holds the kept rows")
        .expect("nothing else needs the rows");
    replica.check_invariants().await;
}

/// The messages people and agents wrote while the channel was open stay where they are, as each
/// author signed them, for the founder and for the people who stay, and each author still edits
/// their own and nobody else's.
#[test]
fn a_channel_made_private_keeps_what_everyone_wrote_for_the_people_in_it() {
    block_on(async {
        let mut world = World::new(9_201).await;
        let before = texts(&mut world.founder, MESSAGES).await;
        let mut channel = world.make_private().await;
        let space = channel.ctx.space;
        let project = world.project.ctx.space;
        pull(&mut world.ana.replica, &mut world.founder, project).await;
        join(
            &mut world.founder,
            &mut channel,
            &mut world.ana,
            Capabilities::ALL,
        )
        .await;

        let (ana_id, bob_id) = (world.ana.id(), world.bob.id());
        let own = committed("item-ana", &ana_id);
        let others = committed("item-bob", &bob_id);
        for replica in [&mut world.founder, &mut world.ana.replica] {
            assert_eq!(texts(replica, MESSAGES).await, before);
            for (table, key) in [
                (chat::CHANNELS_TABLE, CHANNEL),
                (chat::CONVERSATIONS_TABLE, CONVERSATION),
                (chat::ITEMS_TABLE, &own),
                (chat::MESSAGES_TABLE, &others),
                (chat::REVISIONS_TABLE, &format!("{others}:0")),
            ] {
                assert_eq!(row_space(replica, table, key).await, Some(space), "{key}");
            }
            for (item, author) in [
                (&own, ana_id.clone()),
                (&others, bob_id.clone()),
                (&committed("item-agent", &ana_id), agent_of(&ana_id)),
            ] {
                assert_eq!(
                    replica
                        .engine
                        .verified_author(&mut replica.conn, space, chat::MESSAGES_TABLE, item)
                        .await
                        .unwrap(),
                    Some(author),
                    "{item}"
                );
            }
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM sync_baseline_verdicts")
                    .await,
                0
            );
        }
        assert_eq!(
            merge_state(&mut world.founder, space).await,
            merge_state(&mut world.ana.replica, space).await
        );

        // Ana writes on, and deletes a message of her own from before.
        world.ana.replica.enter(space);
        world.founder.enter(space);
        write(
            &mut world.ana.replica,
            &post_sql(&committed("item-later", &ana_id), &ana_id, "human", 5),
        )
        .await;
        let removal = format!(
            "UPDATE chat_communication_messages SET edited_at = {} WHERE item_id = {};",
            quoted(CREATED),
            quoted(&own)
        );
        assert!(write(&mut world.ana.replica, &removal).await.changes >= 1);

        // She cannot write over a message of Bob, who is not in the channel to object.
        world
            .ana
            .replica
            .exec(&format!(
                "UPDATE chat_communication_messages SET edited_at = {} WHERE item_id = {};",
                quoted(CREATED),
                quoted(&others)
            ))
            .await;
        let denied = world.ana.replica.seal().await.unwrap();
        assert_eq!(denied.denied_changes, 1, "{denied:?}");
        assert_eq!(denied.changes, 0, "{denied:?}");

        pull(&mut world.founder, &mut world.ana.replica, space).await;
        assert_eq!(texts(&mut world.founder, MESSAGES).await.len(), 5);
        let edited = "SELECT item_id FROM chat_communication_messages WHERE edited_at IS NOT NULL";
        assert_eq!(texts(&mut world.founder, edited).await, vec![own]);
        assert_eq!(
            merge_state(&mut world.founder, space).await,
            merge_state(&mut world.ana.replica, space).await
        );
        for replica in [&mut world.founder, &mut world.ana.replica] {
            assert_eq!(
                replica
                    .count("SELECT count(*) FROM sync_ops WHERE state = 'held'")
                    .await,
                0
            );
            replica.check_invariants().await;
        }
    });
}

/// A device outside the channel receives no operation of it and drops its rows, an unsent
/// message with them, and nothing the project's log carries brings them back.
#[test]
fn a_device_left_out_of_a_private_channel_keeps_none_of_it() {
    block_on(async {
        let mut world = World::new(9_202).await;
        let channel = world.make_private().await;
        let space = channel.ctx.space;
        let project = world.project.ctx.space;
        let bob_id = world.bob.id();
        let tasks = "SELECT id FROM project_tasks ORDER BY id";
        let kept_tasks = texts(&mut world.bob.replica, tasks).await;
        world
            .bob
            .replica
            .exec(&post_sql(
                &committed("item-unsent", &bob_id),
                &bob_id,
                "human",
                6,
            ))
            .await;
        world.leave_out_bob(&channel).await;
        assert_eq!(channel_rows(&mut world.bob.replica).await, 0);
        assert_eq!(texts(&mut world.bob.replica, tasks).await, kept_tasks);

        // The founder writes on in the channel and in the project.
        world.founder.enter(space);
        let owner = owner_id();
        write(
            &mut world.founder,
            &post_sql(&committed("item-secret", &owner), &owner, "human", 7),
        )
        .await;
        world.founder.enter(project);
        write(
            &mut world.founder,
            &format!(
                "UPDATE projects SET name = 'Renamed' WHERE id = {};",
                quoted(PROJECT)
            ),
        )
        .await;
        pull(&mut world.bob.replica, &mut world.founder, project).await;
        assert_eq!(
            texts(
                &mut world.bob.replica,
                "SELECT name FROM projects WHERE name = 'Renamed'"
            )
            .await
            .len(),
            1
        );
        assert_eq!(channel_rows(&mut world.bob.replica).await, 0);
        assert_eq!(operations(&mut world.bob.replica, space).await, 0);

        // Nothing of the channel waits to be sealed, into the project or anywhere else.
        world.bob.replica.enter(project);
        assert_eq!(world.bob.replica.seal().await.unwrap().changes, 0);
        assert!(
            world
                .bob
                .replica
                .engine
                .drop_kept_base(&mut world.bob.replica.conn, space)
                .await
                .unwrap()
                .is_none()
        );
        world.bob.replica.check_invariants().await;
    });
}

/// A person who joins after their device dropped the channel ends with the same rows, creators,
/// and concurrent versions as a person who never left.
#[test]
fn joining_a_dropped_channel_brings_back_what_a_member_who_stayed_holds() {
    block_on(async {
        let mut world = World::new(9_203).await;
        let project = world.project.ctx.space;
        // Two names given at once while the channel was open stay two versions.
        for (replica, name) in [
            (&mut world.ana.replica, "research"),
            (&mut world.bob.replica, "planning"),
        ] {
            write(
                replica,
                &format!(
                    "UPDATE chat_channels SET name = '{name}' WHERE id = {};",
                    quoted(CHANNEL)
                ),
            )
            .await;
        }
        world.settle_project().await;
        let mut channel = world.make_private().await;
        let space = channel.ctx.space;
        pull(&mut world.ana.replica, &mut world.founder, project).await;
        join(
            &mut world.founder,
            &mut channel,
            &mut world.ana,
            Capabilities::ALL,
        )
        .await;
        world.leave_out_bob(&channel).await;
        world.ana.replica.enter(space);
        let ana_id = world.ana.id();
        write(
            &mut world.ana.replica,
            &post_sql(&committed("item-later", &ana_id), &ana_id, "human", 5),
        )
        .await;
        pull(&mut world.founder, &mut world.ana.replica, space).await;

        join(
            &mut world.founder,
            &mut channel,
            &mut world.bob,
            Capabilities::ALL,
        )
        .await;
        let stayed = merge_state(&mut world.ana.replica, space).await;
        assert_eq!(merge_state(&mut world.founder, space).await, stayed);
        assert_eq!(merge_state(&mut world.bob.replica, space).await, stayed);
        assert_eq!(
            texts(&mut world.bob.replica, MESSAGES).await,
            texts(&mut world.ana.replica, MESSAGES).await
        );
        let name = "SELECT name FROM chat_channels";
        assert_eq!(
            texts(&mut world.bob.replica, name).await,
            texts(&mut world.ana.replica, name).await
        );

        // Bob takes part again, on a message of his own from before.
        let own = committed("item-bob", &world.bob.id());
        world.bob.replica.enter(space);
        write(
            &mut world.bob.replica,
            &format!(
                "UPDATE chat_communication_messages SET edited_at = {} WHERE item_id = {};",
                quoted(CREATED),
                quoted(&own)
            ),
        )
        .await;
        pull(&mut world.founder, &mut world.bob.replica, space).await;
        pull(&mut world.ana.replica, &mut world.founder, space).await;
        let last = merge_state(&mut world.founder, space).await;
        for replica in [&mut world.ana.replica, &mut world.bob.replica] {
            assert_eq!(merge_state(replica, space).await, last);
            replica.check_invariants().await;
        }
    });
}

/// A person who joins the project after the channel went private gets its messages with the
/// project's log and drops them in the same import, while one who meets the bind before it
/// settles cannot join the channel yet.
#[test]
fn a_person_new_to_the_project_never_holds_a_channel_made_private_before() {
    block_on(async {
        let mut world = World::new(9_204).await;
        let mut channel = world.make_private().await;
        let space = channel.ctx.space;
        let mut cleo = Member::new(3, 9_204, 0xc1).await;
        world.founder.enter(world.project.ctx.space);
        join(
            &mut world.founder,
            &mut world.project,
            &mut cleo,
            Capabilities::ALL,
        )
        .await;
        assert_eq!(channel_rows(&mut cleo.replica).await, 0);
        assert_eq!(operations(&mut cleo.replica, space).await, 0);
        cleo.replica.check_invariants().await;

        // The channel's anchor admits her later.
        join(
            &mut world.founder,
            &mut channel,
            &mut cleo,
            Capabilities::ALL,
        )
        .await;
        assert_eq!(
            merge_state(&mut cleo.replica, space).await,
            merge_state(&mut world.founder, space).await
        );
        cleo.replica.check_invariants().await;
    });
}

/// A device that has not reached the bind in the project's log yet leaves the channel for a
/// later try instead of applying it without what it follows.
#[test]
fn a_channel_is_not_imported_before_the_projects_log_reaches_it() {
    block_on(async {
        let mut world = World::new(9_205).await;
        let mut channel = world.make_private().await;
        let encryption = admit_member(
            &mut world.founder,
            &mut channel,
            &world.ana,
            Capabilities::ALL,
        )
        .await;
        let before = world.ana.replica.snapshot().await;
        let early = import(&mut world.founder, &channel, &mut world.ana, &encryption).await;
        assert!(early.is_err(), "{early:?}");
        assert!(world.ana.replica.snapshot().await == before);

        pull(
            &mut world.ana.replica,
            &mut world.founder,
            world.project.ctx.space,
        )
        .await;
        import(&mut world.founder, &channel, &mut world.ana, &encryption)
            .await
            .unwrap();
        world.ana.replica.check_invariants().await;
    });
}

/// A picture a person attached while the channel was open is served to the people in it and no
/// longer to the project.
#[test]
fn a_kept_attachment_is_served_in_the_channel_only() {
    block_on(async {
        let mut world = World::new(9_206).await;
        let project = world.project.ctx.space;
        let diagram = super::bind::attachment(DIAGRAM);
        assert!(super::bind::reaches(&mut world.founder, project, &diagram).await);
        let mut channel = world.make_private().await;
        let space = channel.ctx.space;
        pull(&mut world.ana.replica, &mut world.founder, project).await;
        join(
            &mut world.founder,
            &mut channel,
            &mut world.ana,
            Capabilities::ALL,
        )
        .await;
        world.leave_out_bob(&channel).await;
        for replica in [&mut world.founder, &mut world.ana.replica] {
            assert!(super::bind::reaches(replica, space, &diagram).await);
            assert!(!super::bind::reaches(replica, project, &diagram).await);
        }
        assert!(!super::bind::reaches(&mut world.bob.replica, project, &diagram).await);
        assert!(!super::bind::reaches(&mut world.bob.replica, space, &diagram).await);
    });
}

/// A member of the channel whose modified client creates a message of Bob again, to become its
/// creator while he is not there to object, is held by everyone, and the message stays his.
#[test]
fn nobody_takes_over_a_message_the_channel_kept() {
    block_on(async {
        let mut world = World::new(9_207).await;
        let project = world.project.ctx.space;
        let bob_id = world.bob.id();
        let item = committed("item-bob", &bob_id);
        world.bob.replica.enter(project);
        let mut taken = sealed_change(
            &mut world.bob.replica,
            chat::MESSAGES_TABLE,
            &item,
            ChangeAction::Create,
        )
        .await;
        let mut channel = world.make_private().await;
        let space = channel.ctx.space;
        for member in [&mut world.ana, &mut world.bob] {
            pull(&mut member.replica, &mut world.founder, project).await;
            join(&mut world.founder, &mut channel, member, Capabilities::ALL).await;
        }
        world.ana.replica.enter(space);
        let ana_id = world.ana.id();
        write(
            &mut world.ana.replica,
            &post_sql(&committed("item-later", &ana_id), &ana_id, "human", 5),
        )
        .await;
        for replica in [&mut world.founder, &mut world.bob.replica] {
            pull(replica, &mut world.ana.replica, space).await;
        }
        let kept = merge_state(&mut world.founder, space).await;

        assert!(!taken.groups.is_empty());
        for _ in 0..2 {
            // First as Bob wrote it, then without a claim about who did.
            let forged = forge_change(&mut world.ana.replica, taken.clone()).await;
            for replica in [&mut world.founder, &mut world.bob.replica] {
                let mut copy = replica.clone_device().await;
                copy.enter(space);
                deliver(&mut copy, &forged).await;
                assert_eq!(texts(&mut copy, HELD).await, ["held"]);
                assert_eq!(merge_state(&mut copy, space).await, kept);
            }
            taken.groups.pop();
        }
    });
}
