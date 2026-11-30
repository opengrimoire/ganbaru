//! Fresh roots: a channel its person creates to share with chosen people is held back from
//! every seal on its device, binds into its child space before any of its rows sealed into the
//! parent space, and lands there on every replica, whether it saw the root, received the child
//! space's operations first, or met the bind while the proposer stayed offline. A bind of a root
//! that does not commit to the space's owner is refused and its rows stay held until released;
//! a later Create of the root in the parent, and a Create of the root in its space by anyone
//! but the person its key commits to, are judged the same way on every replica.
//! Nobody but the owner re-Creates a row that roots a space, so a guest cannot take it out of
//! its project.

use ganbaru_sync_contracts::op::GENESIS_PREVIOUS_HASH;
use ganbaru_sync_contracts::{
    AccessLevel, Capabilities, Change, ChangeAction, ChildSpace, Content, Entry, Envelope, Field,
    GroupValue, Header, HlcClock, Operation, ProposalRejection, RowKey, ScopeKind, ScopeRoot,
    SpaceId, SpaceMembership, TableId, Value, VersionVector,
};

use super::block_on;
use super::containment::receive;
use super::people::{admit, device_named, guest, person_device, propose_in_child};
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{
    Identity, Replica, VAULT_ID, anchor_device_key, committed, device_key, owner_id, person,
    quoted, test_charter,
};
use super::seal_firewall::{Shared, project_b_sql, row_space, sealed_create, space_changes};
use crate::enforce::{CREATOR_KEY, Judge, Seen, Siblings};
use crate::manifest::vault::chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE};
use crate::manifest::vault::projects::PROJECTS_TABLE;
use crate::{SpaceContext, SyncError};

const CREATED: &str = "2027-01-01T00:00:00.000Z";
const TASK: &str = "task-a";

/// The key of a channel `unique` minted by the person with contact id `person_id`.
fn channel_key(unique: &str, person_id: &str) -> String {
    committed(&format!("channel-{unique}"), person_id)
}

fn channel_root(key: &str) -> ScopeRoot {
    ScopeRoot {
        kind: ScopeKind::ChatChannel,
        key: RowKey::new(key).unwrap(),
    }
}

/// The conversation of channel `channel`.
fn conversation_of(channel: &str) -> String {
    format!("conversation-of-{channel}")
}

/// SQL for channel `channel` of [`PROJECT`] with its conversation.
fn channel_sql(channel: &str) -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ({conversation}, '{PROJECT}', 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ({channel}, '{PROJECT}', {conversation}, 'private', {created}, {created});",
        conversation = quoted(&conversation_of(channel)),
        channel = quoted(channel),
    )
}

/// The child space entry that binds `root` to `shared`.
fn child_entry(shared: &Shared, root: &ScopeRoot) -> Entry {
    Entry::ChildSpace(ChildSpace {
        charter_digest: shared.charter,
        space: shared.ctx.space,
        root: root.clone(),
        membership: SpaceMembership::Explicit,
    })
}

/// An anchor that sealed [`PROJECT`] with [`TASK`], and `members` replicas that pulled it.
async fn vault(salt: u64, members: usize) -> (Replica, Vec<Replica>) {
    let mut anchor = Replica::anchor(0, salt).await;
    anchor
        .exec(&format!("{}{}", project_sql(), task_sql(TASK, "Write", 1)))
        .await;
    anchor.seal().await.unwrap();
    let mut replicas = Vec::with_capacity(members);
    for index in 1..=members {
        let mut member = Replica::new(index, salt).await;
        member.pull(&mut anchor).await;
        replicas.push(member);
    }
    (anchor, replicas)
}

/// Holds `channel` on `replica`, creates it, and seals: nothing of it may seal.
async fn create_held(replica: &mut Replica, channel: &str) {
    let root = channel_root(channel);
    replica
        .engine
        .hold_root(&mut replica.conn, &root, replica.now_ms)
        .await
        .unwrap();
    replica.exec(&channel_sql(channel)).await;
    let report = replica.seal().await.unwrap();
    assert!(report.invalid_rows.is_empty(), "{report:?}");
    assert_eq!(report.pending_scope_rows, 2, "{report:?}");
    assert_eq!(report.changes, 0, "{report:?}");
    for (table, key) in held_rows(channel) {
        assert_eq!(row_space(replica, table, &key).await, None);
    }
}

fn held_rows(channel: &str) -> [(ganbaru_sync_contracts::TableId, String); 2] {
    [
        (CHANNELS_TABLE, channel.to_string()),
        (CONVERSATIONS_TABLE, conversation_of(channel)),
    ]
}

async fn held(replica: &mut Replica, channel: &str) -> bool {
    replica
        .engine
        .root_held(&mut replica.conn, &channel_root(channel))
        .await
        .unwrap()
}

async fn channels(replica: &mut Replica) -> i64 {
    replica.count("SELECT COUNT(*) FROM chat_channels").await
}

/// The outcome and freshness of the bind of `channel` on `replica`.
async fn bind_state(replica: &mut Replica, channel: &str) -> Option<String> {
    replica
        .scalar_text(&format!(
            "SELECT outcome || ':' || fresh FROM sync_binds WHERE root_key = {}",
            quoted(channel)
        ))
        .await
}

/// Founds the space of `channel` on the anchor and sequences its bind, returning the space and
/// the bind's revision.
async fn bind(anchor: &mut Replica, channel: &str, salt: u8) -> (Shared, u64) {
    bind_root(anchor, channel_root(channel), salt).await
}

/// Founds the space of `root` on the anchor and sequences its bind, returning the space and the
/// bind's revision.
async fn bind_root(anchor: &mut Replica, root: ScopeRoot, salt: u8) -> (Shared, u64) {
    let shared = Shared::found_root(anchor, root.clone(), salt).await;
    let revision = anchor
        .sequence(child_entry(&shared, &root))
        .await
        .unwrap()
        .unwrap();
    anchor.apply_all().await.unwrap();
    (shared, revision)
}

/// Enrolls `member` in the bound space and makes both replicas act in it.
async fn enter(anchor: &mut Replica, member: &mut Replica, shared: Shared, seed: u8) -> SpaceId {
    let mut shared = shared;
    let space = shared.ctx.space;
    let writer = shared.enroll(anchor, member.index, seed).await;
    shared.install_on(member, writer).await;
    let Shared {
        ctx,
        anchor: emitter,
        ..
    } = shared;
    anchor.hold(ctx, emitter);
    anchor.enter(space);
    member.enter(space);
    space
}

/// A held channel binds as a fresh root on a replica that never saw it and lands in its space
/// once the proposer, offline from the space until then, seals it.
#[test]
fn a_fresh_channel_binds_unseen_and_lands_in_its_space_when_the_proposer_seals() {
    block_on(async {
        let (mut anchor, mut members) = vault(301, 2).await;
        let mut outsider = members.pop().unwrap();
        let mut member = members.pop().unwrap();
        let channel = channel_key("fresh", &owner_id());
        create_held(&mut anchor, &channel).await;
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 0);

        let (shared, _) = bind(&mut anchor, &channel, 0x31).await;
        assert!(!held(&mut anchor, &channel).await);
        member.pull(&mut anchor).await;
        outsider.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut member, &mut outsider] {
            assert_eq!(
                bind_state(replica, &channel).await.as_deref(),
                Some("applied:1")
            );
            assert_eq!(channels(replica).await, i64::from(replica.index == 0));
        }

        // The bound space waits for content while the proposer has not sealed into it.
        let space = enter(&mut anchor, &mut member, shared, 0x32).await;
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 0);
        let report = anchor.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        assert_eq!(report.changes, 2, "{report:?}");
        member.pull(&mut anchor).await;
        for (table, key) in held_rows(&channel) {
            assert_eq!(row_space(&mut anchor, table, &key).await, Some(space));
            assert_eq!(row_space(&mut member, table, &key).await, Some(space));
            assert_eq!(row_space(&mut outsider, table, &key).await, None);
        }
        assert_eq!(channels(&mut member).await, 1);
        member.check_invariants().await;
        anchor.check_invariants().await;
    });
}

/// The space's operations that reach a member before the parent's bind wait, and apply once
/// the bind does.
#[test]
fn a_fresh_space_operation_delivered_before_the_bind_waits_for_it() {
    block_on(async {
        let (mut anchor, mut members) = vault(302, 1).await;
        let mut member = members.pop().unwrap();
        let channel = channel_key("early", &owner_id());
        create_held(&mut anchor, &channel).await;
        let (shared, _) = bind(&mut anchor, &channel, 0x33).await;
        let ctx = shared.ctx.clone();
        let personal = anchor.ctx.space;
        let space = enter(&mut anchor, &mut member, shared, 0x34).await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        let ops = anchor
            .engine
            .ops_after(&mut anchor.conn, &ctx, &VersionVector::new(), 1024 * 1024)
            .await
            .unwrap()
            .ops;
        let early = receive(&mut member, &ctx, &ops).await;
        assert_eq!(early.applied, 0, "{early:?}");
        assert_eq!(channels(&mut member).await, 0);

        anchor.enter(personal);
        member.enter(personal);
        member.pull(&mut anchor).await;
        assert_eq!(
            bind_state(&mut member, &channel).await.as_deref(),
            Some("applied:1")
        );
        member.enter(space);
        member.apply_all().await.unwrap();
        assert_eq!(channels(&mut member).await, 1);
        assert_eq!(
            row_space(&mut member, CHANNELS_TABLE, &channel).await,
            Some(space)
        );
        member.check_invariants().await;
    });
}

/// A held channel stays out of every seal, with later rows under it, until a bind applies.
#[test]
fn a_held_channel_and_rows_under_it_never_seal_into_the_parent() {
    block_on(async {
        let (mut anchor, mut members) = vault(303, 1).await;
        let mut member = members.pop().unwrap();
        let channel = channel_key("quiet", &owner_id());
        create_held(&mut anchor, &channel).await;
        anchor
            .exec(&format!(
                "UPDATE chat_conversations SET last_activity_at = '2027-01-02T00:00:00.000Z'
                 WHERE id = {};
                 UPDATE project_tasks SET title = 'Edited' WHERE id = '{TASK}';",
                quoted(&conversation_of(&channel))
            ))
            .await;
        for _ in 0..3 {
            let report = anchor.seal().await.unwrap();
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            assert_eq!(report.pending_scope_rows, 2, "{report:?}");
            member.pull(&mut anchor).await;
        }
        assert_eq!(channels(&mut member).await, 0);
        assert_eq!(
            member
                .scalar_text(&format!(
                    "SELECT title FROM project_tasks WHERE id = '{TASK}'"
                ))
                .await
                .as_deref(),
            Some("Edited")
        );
        let captured = format!(
            "SELECT COUNT(*) FROM sync_capture WHERE table_id = {}",
            CHANNELS_TABLE.0
        );
        assert_eq!(anchor.count(&captured).await, 1);
        assert!(held(&mut anchor, &channel).await);
    });
}

/// A bind of a root whose key does not commit to the space's owner is refused, its rows stay
/// held, and releasing them seals them into the parent, after which the root cannot be held.
#[test]
fn a_refused_fresh_bind_keeps_the_rows_held_until_they_are_released() {
    block_on(async {
        let (mut anchor, mut members) = vault(304, 1).await;
        let mut member = members.pop().unwrap();
        let other = guest(0x35).public_key().contact_id();
        for (unique, channel) in [
            ("foreign", channel_key("foreign", &other)),
            ("plain", "channel-plain".to_string()),
        ] {
            create_held(&mut anchor, &channel).await;
            let root = channel_root(&channel);
            let shared = Shared::found_root(&mut anchor, root.clone(), unique.len() as u8).await;
            assert_eq!(
                anchor.sequence(child_entry(&shared, &root)).await.unwrap(),
                Err(ProposalRejection::WrongSpace),
                "{unique}"
            );
            let report = anchor.seal().await.unwrap();
            assert_eq!(report.pending_scope_rows, 2, "{report:?}");
            assert!(held(&mut anchor, &channel).await);

            assert!(
                anchor
                    .engine
                    .release_root(&mut anchor.conn, &root)
                    .await
                    .unwrap()
            );
            let report = anchor.seal().await.unwrap();
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            assert_eq!(report.pending_scope_rows, 0, "{report:?}");
            for (table, key) in held_rows(&channel) {
                assert_eq!(
                    row_space(&mut anchor, table, &key).await,
                    Some(anchor.ctx.space)
                );
            }
            let again = anchor
                .engine
                .hold_root(&mut anchor.conn, &root, anchor.now_ms)
                .await;
            assert!(
                matches!(again, Err(SyncError::InvalidRequest(_))),
                "{again:?}"
            );
        }
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 2);
    });
}

/// Discarding a held channel before its founding deletes its rows and releases the hold in one
/// transaction, and nothing of it ever seals: no change, no tombstone, and no pending capture.
#[test]
fn a_discarded_held_channel_never_seals_its_rows_or_their_deletion() {
    block_on(async {
        let (mut anchor, mut members) = vault(305, 1).await;
        let mut member = members.pop().unwrap();
        let channel = channel_key("dropped", &owner_id());
        create_held(&mut anchor, &channel).await;
        let root = channel_root(&channel);
        anchor.exec("BEGIN").await;
        anchor
            .exec(&format!(
                "DELETE FROM chat_conversations WHERE id = {}",
                quoted(&conversation_of(&channel))
            ))
            .await;
        assert!(
            anchor
                .engine
                .release_root(&mut anchor.conn, &root)
                .await
                .unwrap()
        );
        anchor.exec("COMMIT").await;
        assert_eq!(channels(&mut anchor).await, 0);
        for _ in 0..2 {
            let report = anchor.seal().await.unwrap();
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            assert_eq!(report.pending_scope_rows, 0, "{report:?}");
            assert_eq!(report.changes, 0, "{report:?}");
        }
        for (table, key) in held_rows(&channel) {
            assert_eq!(row_space(&mut anchor, table, &key).await, None);
            let tombstones = format!(
                "SELECT COUNT(*) FROM sync_tombstones WHERE table_id = {} AND row_key = {}",
                table.0,
                quoted(&key)
            );
            assert_eq!(anchor.count(&tombstones).await, 0);
        }
        assert_eq!(anchor.count("SELECT COUNT(*) FROM sync_capture").await, 0);
        assert!(!held(&mut anchor, &channel).await);
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 0);
    });
}

/// The operation of `member`'s writer after its last one carrying `changes`, signed as if it
/// knew authorization revision `revision`.
async fn parent_create(
    member: &mut Replica,
    changes: Vec<Change>,
    revision: Option<u64>,
) -> Vec<u8> {
    let last = member.own_ops().await.pop().expect("the member sealed");
    let envelope = Envelope::decode(&last).unwrap();
    let previous = envelope.operation().unwrap();
    Operation {
        space: previous.space,
        writer: previous.writer,
        seq: previous.seq + 1,
        previous_hash: envelope.hash(),
        header: Header {
            clock: HlcClock::new(previous.header.clock).tick(member.now_ms + 1),
            manifest_version: previous.header.manifest_version,
            authorization_revision: revision.unwrap_or(previous.header.authorization_revision),
            key_epoch: 0,
            group_continues: false,
            dependencies: Vec::new(),
        },
        content: Content::Changes(changes),
    }
    .seal(&member.identity.key)
    .unwrap()
    .into_bytes()
}

/// A Create of a fresh root in the parent space after its bind is held when its writer saw the
/// bind and skipped when it did not, alike on a member of the bound space and on a replica
/// outside it, and the root never lands in the parent.
#[test]
fn a_parent_create_of_a_fresh_root_after_its_bind_is_judged_alike_everywhere() {
    block_on(async {
        for (covered, salt) in [(true, 305), (false, 306)] {
            let (mut anchor, mut members) = vault(salt, 3).await;
            let mut member = members.pop().unwrap();
            let mut outsider = members.pop().unwrap();
            let mut writer = members.pop().unwrap();
            writer
                .exec(&format!(
                    "UPDATE project_tasks SET title = 'Mine' WHERE id = '{TASK}'"
                ))
                .await;
            writer.seal().await.unwrap();
            anchor.pull(&mut writer).await;
            outsider.pull(&mut anchor).await;
            let channel = channel_key("raced", &owner_id());
            create_held(&mut anchor, &channel).await;
            let (shared, revision) = bind(&mut anchor, &channel, salt as u8).await;
            let ctx: SpaceContext = shared.ctx.clone();
            let personal = anchor.ctx.space;
            writer.pull(&mut anchor).await;
            outsider.pull(&mut anchor).await;
            member.pull(&mut anchor).await;
            let space = enter(&mut anchor, &mut member, shared, salt as u8 + 1).await;
            assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
            let change = sealed_create(&mut anchor, &ctx, CHANNELS_TABLE, &channel).await;
            anchor.enter(personal);
            let bytes = parent_create(&mut writer, vec![change], covered.then_some(revision)).await;

            let mut reports = Vec::new();
            for replica in [&mut anchor, &mut outsider] {
                let ctx = replica.ctx.clone();
                let report = receive(replica, &ctx, std::slice::from_ref(&bytes)).await;
                reports.push((report.applied, report.held));
                assert_ne!(
                    row_space(replica, CHANNELS_TABLE, &channel).await,
                    Some(personal),
                    "covered {covered}"
                );
            }
            assert_eq!(reports[0], reports[1], "covered {covered}");
            if covered {
                assert_eq!(reports[0], (0, 1), "the covered create is held");
            } else {
                assert_eq!(reports[0].1, 0, "the uncovered create is skipped");
            }
            assert_eq!(
                row_space(&mut anchor, CHANNELS_TABLE, &channel).await,
                Some(space)
            );
            assert_eq!(channels(&mut outsider).await, 0);
        }
    });
}

/// In the bound space, a Create of a fresh root is denied to everyone but the person its key
/// commits to.
#[test]
fn a_create_of_a_fresh_root_by_another_person_is_denied_in_its_space() {
    block_on(async {
        let (mut anchor, mut members) = vault(307, 1).await;
        let mut member = members.pop().unwrap();
        let channel = channel_key("owned", &owner_id());
        create_held(&mut anchor, &channel).await;
        let (shared, _) = bind(&mut anchor, &channel, 0x37).await;
        let ctx = shared.ctx.clone();
        enter(&mut anchor, &mut member, shared, 0x38).await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        // Judged under no project: a member filing the channel under a project the space does
        // not carry is refused for that alone, whoever its key commits to.
        let change = unfiled(&sealed_create(&mut anchor, &ctx, CHANNELS_TABLE, &channel).await);
        let full = AccessLevel::FullAccess.capabilities();
        let judged = |key| Judge::member(ctx.space, key, full);
        let forger = guest(0x39).public_key();
        let creator = anchor.person.public_key();
        for (key, expected) in [(forger, Some(CREATOR_KEY)), (creator, None)] {
            let denial = judged(key)
                .denies(
                    &anchor.engine,
                    &mut anchor.conn,
                    &change,
                    Siblings::of(std::slice::from_ref(&change)),
                    Seen::Local,
                    true,
                )
                .await
                .unwrap();
            assert_eq!(denial, expected);
        }

        // A member that joined the space from a checkpoint records the root without the
        // parent's log or its bind, and judges alike.
        let mut joiner = Replica::new(2, 307).await;
        let joined = Shared::found_root(&mut joiner, channel_root(&channel), 0x3a).await;
        let space = joined.ctx.space;
        crate::bind::record_joined_root(
            &joiner.engine,
            &mut joiner.conn,
            space,
            &channel_root(&channel),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(joiner.count("SELECT COUNT(*) FROM sync_binds").await, 0);
        for (key, expected) in [(forger, Some(CREATOR_KEY)), (creator, None)] {
            let denial = Judge::member(space, key, full)
                .denies(
                    &joiner.engine,
                    &mut joiner.conn,
                    &change,
                    Siblings::of(std::slice::from_ref(&change)),
                    Seen::Local,
                    true,
                )
                .await
                .unwrap();
            assert_eq!(denial, expected, "on the joiner");
        }
    });
}

/// The plain key of the channel a forger seals before forging a fresh root's Create.
const DECOY: &str = "channel-decoy";

/// `change` under key `row`, with every text value `from` it writes replaced by `to` and the
/// value hashes recomputed: a forged Create no honest seal would emit.
fn rekeyed(change: &Change, row: &str, from: &str, to: &str) -> Change {
    let groups = change
        .groups
        .iter()
        .map(|group| {
            let fields = group
                .value
                .fields()
                .iter()
                .map(|field| match field {
                    Field::Text(text) if text == from => Field::Text(to.to_owned()),
                    other => other.clone(),
                })
                .collect();
            GroupValue::new(change.table, group.group, Value::new(fields).unwrap())
        })
        .collect();
    Change {
        row: RowKey::new(row).unwrap(),
        groups,
        ..change.clone()
    }
}

/// The rows a forger seals in [`sibling_create_of_a_fresh_root_is_denied_whatever_arrives_first`]:
/// a conversation and `channel` in the sibling project, both under plain keys.
fn sibling_channel_sql(channel: &str) -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-forged', 'project-b', 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ({channel}, 'project-b', 'conversation-forged', 'forged', {created}, {created});",
        channel = quoted(channel),
    )
}

/// Whether `replica` records the row of `channel` in `chat_channels`.
async fn has_channel(replica: &mut Replica, channel: &str) -> bool {
    replica
        .count(&format!(
            "SELECT COUNT(*) FROM chat_channels WHERE id = {}",
            quoted(channel)
        ))
        .await
        == 1
}

/// A person with full access to a sibling shared project reads a fresh root's key from its bind
/// and creates it in the sibling space. Every replica denies that Create, whether it arrives
/// before or after the bind, so the root never lands in the sibling and the replicas end alike.
#[test]
fn sibling_create_of_a_fresh_root_is_denied_whatever_arrives_first() {
    block_on(async {
        const SALT: u64 = 311;
        let mut anchor = Replica::anchor(0, SALT).await;
        anchor
            .exec(&format!(
                "{}{}{}",
                project_sql(),
                task_sql(TASK, "Write", 1),
                project_b_sql()
            ))
            .await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        let personal = anchor.ctx.space;
        let mut early = Replica::new(1, SALT).await;
        let mut late = Replica::new(3, SALT).await;
        let mut forger = Replica::new(2, SALT).await;

        // The owner shares the second project with the forger at full access.
        let sibling_root = ScopeRoot {
            kind: ScopeKind::Project,
            key: RowKey::new("project-b").unwrap(),
        };
        let mut sibling = Shared::found_root(&mut anchor, sibling_root.clone(), 0x41).await;
        anchor
            .sequence(child_entry(&sibling, &sibling_root))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        for replica in [&mut early, &mut late, &mut forger] {
            replica.pull(&mut anchor).await;
        }
        let holder = guest(0x42);
        let label = "guest-42.desktop";
        let device = device_named(label);
        propose_in_child(
            &mut anchor,
            &mut sibling,
            &anchor_device_key(&person()),
            admit(
                &holder.public_key(),
                AccessLevel::FullAccess.capabilities(),
                None,
            ),
        )
        .await
        .unwrap();
        propose_in_child(
            &mut anchor,
            &mut sibling,
            &device_key(&holder, 2),
            person_device(&holder, label, 2),
        )
        .await
        .unwrap();
        let early_writer = sibling.enroll(&mut anchor, 1, 0x43).await;
        let late_writer = sibling.enroll(&mut anchor, 3, 0x44).await;
        sibling.install_on(&mut early, early_writer).await;
        sibling.install_on(&mut late, late_writer).await;
        forger.act_as(&holder, [0x45; 32], &device);
        sibling
            .install_on(
                &mut forger,
                Identity::new([0x46; 32], &device_key(&holder, 2), &device, None),
            )
            .await;
        let Shared {
            ctx: sibling_ctx,
            anchor: emitter,
            ..
        } = sibling;
        let space = sibling_ctx.space;
        anchor.hold(sibling_ctx.clone(), emitter);
        anchor.enter(space);
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        for replica in [&mut early, &mut late, &mut forger] {
            replica.enter(space);
            replica.pull(&mut anchor).await;
        }
        assert_eq!(
            row_space(
                &mut forger,
                crate::manifest::vault::projects::PROJECTS_TABLE,
                "project-b"
            )
            .await,
            Some(space)
        );

        // The owner binds a fresh channel. The forger, without that bind, seals a channel of its
        // own in the sibling project and forges the same Create under the fresh root's key,
        // which its honest engine would never seal.
        anchor.enter(personal);
        let channel = channel_key("sibling", &owner_id());
        create_held(&mut anchor, &channel).await;
        bind(&mut anchor, &channel, 0x47).await;
        forger.exec(&sibling_channel_sql(DECOY)).await;
        let sealed = forger.seal().await.unwrap();
        assert_eq!(sealed.changes, 2, "{sealed:?}");
        // The forged channel gets a conversation of its own, as no conversation has two.
        let conversation = sealed_create(
            &mut forger,
            &sibling_ctx,
            CONVERSATIONS_TABLE,
            "conversation-forged",
        )
        .await;
        let decoy = sealed_create(&mut forger, &sibling_ctx, CHANNELS_TABLE, DECOY).await;
        let changes = vec![
            rekeyed(
                &conversation,
                "conversation-root",
                "conversation-forged",
                "conversation-root",
            ),
            rekeyed(&decoy, &channel, "conversation-forged", "conversation-root"),
        ];
        let mut forged = forger.own_ops().await;
        forged.push(parent_create(&mut forger, changes, None).await);

        // One replica meets the forged Create before the bind, the other after it.
        let before = receive(&mut early, &sibling_ctx, &forged).await;
        early.enter(personal);
        early.pull(&mut anchor).await;
        late.enter(personal);
        late.pull(&mut anchor).await;
        late.enter(space);
        let after = receive(&mut late, &sibling_ctx, &forged).await;
        assert_eq!(before.held, 1, "{before:?}");
        assert_eq!(
            (before.applied, before.held),
            (after.applied, after.held),
            "{after:?}"
        );
        assert!(has_channel(&mut late, DECOY).await);
        early.enter(space);
        for replica in [&mut early, &mut late] {
            assert!(!has_channel(replica, &channel).await);
            assert_eq!(row_space(replica, CHANNELS_TABLE, &channel).await, None);
            assert_eq!(
                bind_state(replica, &channel).await.as_deref(),
                Some("applied:1")
            );
        }
        assert_eq!(early.domain_dump().await, late.domain_dump().await);
    });
}

/// The first two operations of `member`'s writer in its current space at authorization
/// revision `revision`: its genesis, then `changes` with a context covering the operation
/// `seen` and a clock past it, which the member's honest seal would refuse.
fn forged_first(
    member: &Replica,
    changes: Vec<Change>,
    revision: u64,
    seen: &[u8],
) -> Vec<Vec<u8>> {
    let seen = Envelope::decode(seen).unwrap();
    let seen_operation = seen.operation().unwrap();
    let mut clock = HlcClock::new(seen_operation.header.clock);
    let header = |clock, dependencies| Header {
        clock,
        manifest_version: u32::from(member.engine.manifest().version),
        authorization_revision: revision,
        key_epoch: 0,
        group_continues: false,
        dependencies,
    };
    let genesis = Operation {
        space: member.ctx.space,
        writer: member.identity.id(),
        seq: 1,
        previous_hash: GENESIS_PREVIOUS_HASH,
        header: header(clock.tick(member.now_ms), Vec::new()),
        content: Content::Genesis(member.identity.certificate.clone()),
    }
    .seal(&member.identity.key)
    .unwrap();
    let forged = Operation {
        space: member.ctx.space,
        writer: member.identity.id(),
        seq: 2,
        previous_hash: genesis.hash(),
        header: header(
            clock.tick(member.now_ms),
            vec![(seen.writer, seen_operation.seq)],
        ),
        content: Content::Changes(changes),
    }
    .seal(&member.identity.key)
    .unwrap();
    vec![genesis.into_bytes(), forged.into_bytes()]
}

/// `change` with every [`PROJECT`] it writes left empty and the value hashes recomputed.
fn unfiled(change: &Change) -> Change {
    let groups = change
        .groups
        .iter()
        .map(|group| {
            let fields = group
                .value
                .fields()
                .iter()
                .map(|field| match field {
                    Field::Text(text) if text == PROJECT => Field::Null,
                    other => other.clone(),
                })
                .collect();
            GroupValue::new(change.table, group.group, Value::new(fields).unwrap())
        })
        .collect();
    Change {
        groups,
        ..change.clone()
    }
}

/// `change` with its conversation archived at [`CREATED`] and the value hash recomputed.
fn archived(change: &Change) -> Change {
    let lifecycle = crate::manifest::vault::chat::conversation_group::LIFECYCLE;
    let groups = change
        .groups
        .iter()
        .map(|group| match group.group == lifecycle {
            true => GroupValue::new(
                change.table,
                lifecycle,
                Value::new(vec![Field::Text(CREATED.to_owned())]).unwrap(),
            ),
            false => group.clone(),
        })
        .collect();
    Change {
        groups,
        ..change.clone()
    }
}

/// A space root shared out of the personal space, which the owner created under a plain key.
struct SharedRoot<'a> {
    /// SQL creating the root and the rows it needs, filed in [`PROJECT`].
    sql: &'a str,
    root: ScopeRoot,
    /// The forged row: the root, or a row the root's rules leave to the owner.
    table: ganbaru_sync_contracts::TableId,
    row: &'a str,
    /// The guest's rewrite of the owner's Create of the row.
    forge: fn(&Change) -> Change,
    /// SQL reading the field the forgery rewrites, and the value the owner left in it.
    probe: &'a str,
    kept: &'a str,
}

/// Shares `shared` with a guest holding every capability, whose modified client forges a later
/// Create of the shared row, as the first operation of its chain. One replica meets the forgery
/// before the owner's baseline restates the row, the other after it: both hold it, keep the
/// owner's row, and end alike.
async fn forged_recreate_is_held(salt: u64, seed: u8, shared: SharedRoot<'_>) {
    let (mut anchor, mut members) = vault(salt, 3).await;
    let mut forger = members.pop().unwrap();
    let mut late = members.pop().unwrap();
    let mut early = members.pop().unwrap();
    anchor.exec(shared.sql).await;
    anchor.seal().await.unwrap();
    let (mut space, _) = bind_root(&mut anchor, shared.root.clone(), seed).await;
    for replica in [&mut early, &mut late, &mut forger] {
        replica.pull(&mut anchor).await;
    }
    let holder = guest(seed + 1);
    let label = format!("guest-{seed}.desktop");
    let device = device_named(&label);
    propose_in_child(
        &mut anchor,
        &mut space,
        &anchor_device_key(&person()),
        admit(&holder.public_key(), Capabilities::ALL, None),
    )
    .await
    .unwrap();
    let revision = propose_in_child(
        &mut anchor,
        &mut space,
        &device_key(&holder, 3),
        person_device(&holder, &label, 3),
    )
    .await
    .unwrap();
    let early_writer = space.enroll(&mut anchor, 1, seed + 2).await;
    let late_writer = space.enroll(&mut anchor, 2, seed + 3).await;
    space.install_on(&mut early, early_writer).await;
    space.install_on(&mut late, late_writer).await;
    forger.act_as(&holder, [seed + 4; 32], &device);
    space
        .install_on(
            &mut forger,
            Identity::new([seed + 5; 32], &device_key(&holder, 3), &device, None),
        )
        .await;
    let Shared {
        ctx,
        anchor: emitter,
        ..
    } = space;
    anchor.hold(ctx.clone(), emitter);
    anchor.enter(ctx.space);
    for replica in [&mut early, &mut late, &mut forger] {
        replica.enter(ctx.space);
        replica.pull(&mut anchor).await;
    }

    // The owner's baseline restates the row in the space; the guest forges its Create again.
    let baseline = anchor.seal().await.unwrap();
    assert!(baseline.invalid_rows.is_empty(), "{baseline:?}");
    let original = sealed_create(&mut anchor, &ctx, shared.table, shared.row).await;
    let restated = anchor.own_ops().await.pop().unwrap();
    let forged = forged_first(
        &forger,
        vec![(shared.forge)(&original)],
        revision,
        &restated,
    );

    receive(&mut early, &ctx, &forged).await;
    early.pull(&mut anchor).await;
    late.pull(&mut anchor).await;
    receive(&mut late, &ctx, &forged).await;
    for replica in [&mut early, &mut late] {
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM sync_ops WHERE state = 'held'")
                .await,
            1
        );
        assert_eq!(
            replica.scalar_text(shared.probe).await.as_deref(),
            Some(shared.kept)
        );
    }
    assert_eq!(early.domain_dump().await, late.domain_dump().await);
}

/// A full-access guest of a channel's space cannot archive the channel's conversation by
/// re-Creating it under its plain key with a later clock.
#[test]
fn a_full_access_channel_guest_cannot_archive_the_conversation_by_recreating_it() {
    block_on(async {
        const CHANNEL: &str = "channel-guests";
        let conversation = conversation_of(CHANNEL);
        let probe = format!(
            "SELECT IFNULL(archived_at, 'active') FROM chat_conversations WHERE id = {}",
            quoted(&conversation)
        );
        let shared = SharedRoot {
            sql: &channel_sql(CHANNEL),
            root: channel_root(CHANNEL),
            table: CONVERSATIONS_TABLE,
            row: &conversation,
            forge: archived,
            probe: &probe,
            kept: "active",
        };
        forged_recreate_is_held(312, 0x50, shared).await;
    });
}

/// A full-access member of a page's space cannot take the page out of its project by
/// re-Creating it under its plain key with a later clock.
#[test]
fn notes_page_full_access_member_cannot_take_the_page_out_of_its_project_by_recreating_it() {
    block_on(async {
        const PAGE: &str = "page-filed";
        let created = quoted(CREATED);
        let sql = format!(
            "INSERT INTO notes_pages
                 (id, parent_type, project_id, title, created_time, last_edited_time)
             VALUES ({page}, 'workspace', '{PROJECT}', 'Filed', {created}, {created});",
            page = quoted(PAGE),
        );
        let probe = format!(
            "SELECT project_id FROM notes_pages WHERE id = {}",
            quoted(PAGE)
        );
        let shared = SharedRoot {
            sql: &sql,
            root: ScopeRoot {
                kind: ScopeKind::NotesPage,
                key: RowKey::new(PAGE).unwrap(),
            },
            table: crate::manifest::vault::notes::PAGES_TABLE,
            row: PAGE,
            forge: unfiled,
            probe: &probe,
            kept: PROJECT,
        };
        forged_recreate_is_held(313, 0x60, shared).await;
    });
}

/// A direct conversation held from its creation binds as a fresh root of its own kind and lands
/// in its space, never in the parent.
#[test]
fn a_fresh_direct_conversation_binds_and_lands_in_its_space() {
    block_on(async {
        let (mut anchor, mut members) = vault(308, 1).await;
        let mut member = members.pop().unwrap();
        let key = committed("conversation-direct", &owner_id());
        let root = ScopeRoot {
            kind: ScopeKind::ChatConversation,
            key: RowKey::new(&key).unwrap(),
        };
        anchor
            .engine
            .hold_root(&mut anchor.conn, &root, anchor.now_ms)
            .await
            .unwrap();
        let created = quoted(CREATED);
        anchor
            .exec(&format!(
                "INSERT INTO chat_conversations
                    (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
                 VALUES ({}, '{PROJECT}', 'direct_message', {created}, {created}, {created});",
                quoted(&key)
            ))
            .await;
        let report = anchor.seal().await.unwrap();
        assert_eq!(
            (report.pending_scope_rows, report.changes),
            (1, 0),
            "{report:?}"
        );
        member.pull(&mut anchor).await;

        let (shared, _) = bind_root(&mut anchor, root.clone(), 0x3b).await;
        assert!(
            !anchor
                .engine
                .root_held(&mut anchor.conn, &root)
                .await
                .unwrap()
        );
        member.pull(&mut anchor).await;
        let space = enter(&mut anchor, &mut member, shared, 0x3c).await;
        let report = anchor.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        assert_eq!(report.changes, 1, "{report:?}");
        member.pull(&mut anchor).await;
        for replica in [&mut anchor, &mut member] {
            assert_eq!(
                row_space(replica, CONVERSATIONS_TABLE, &key).await,
                Some(space)
            );
        }
        member.check_invariants().await;
    });
}

/// A snapshot copy carries the hold with the rows it holds back, so an edit on the copy never
/// seals them into the parent, and the copy settles the bind as fresh.
#[test]
fn a_snapshot_copy_keeps_a_held_root_out_of_the_parent() {
    block_on(async {
        let (mut anchor, _) = vault(309, 0).await;
        let channel = channel_key("copied", &owner_id());
        create_held(&mut anchor, &channel).await;
        let mut copy = anchor.clone_installation(1).await;
        crate::local::prepare_snapshot_copy(&mut copy.conn, copy.engine.manifest())
            .await
            .unwrap();
        copy.rotate();
        assert!(held(&mut copy, &channel).await);
        copy.exec(&format!(
            "UPDATE chat_channels SET name = 'renamed' WHERE id = {}",
            quoted(&channel)
        ))
        .await;
        let report = copy.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        assert_eq!(report.changes, 0, "{report:?}");
        assert!(report.pending_scope_rows >= 1, "{report:?}");
        for (table, key) in held_rows(&channel) {
            assert_eq!(row_space(&mut copy, table, &key).await, None);
        }

        bind(&mut anchor, &channel, 0x3d).await;
        copy.pull(&mut anchor).await;
        assert_eq!(
            bind_state(&mut copy, &channel).await.as_deref(),
            Some("applied:1")
        );
        assert!(!held(&mut copy, &channel).await);
        assert_eq!(row_space(&mut copy, CHANNELS_TABLE, &channel).await, None);
    });
}

/// Reset sync state keeps the hold, so republishing every row leaves the held root out of the
/// new personal space.
#[test]
fn reset_sync_state_keeps_a_held_root_out_of_the_republished_space() {
    block_on(async {
        let (mut anchor, _) = vault(310, 0).await;
        let channel = channel_key("reset", &owner_id());
        create_held(&mut anchor, &channel).await;
        crate::local::reset_sync_state(&mut anchor.conn)
            .await
            .unwrap();
        let ctx = anchor.ctx.clone();
        anchor
            .engine
            .init_space(&mut anchor.conn, VAULT_ID, anchor.now_ms)
            .await
            .unwrap();
        anchor
            .engine
            .seed_captures(&mut anchor.conn, anchor.now_ms)
            .await
            .unwrap();
        let charter = test_charter(&anchor.person, ctx.space);
        anchor
            .engine
            .install_charter(&mut anchor.conn, &ctx, &charter)
            .await
            .unwrap();
        anchor.rotate();
        let report = anchor.seal().await.unwrap();
        assert!(report.invalid_rows.is_empty(), "{report:?}");
        assert_eq!(report.pending_scope_rows, 2, "{report:?}");
        assert!(held(&mut anchor, &channel).await);
        for (table, key) in held_rows(&channel) {
            assert_eq!(row_space(&mut anchor, table, &key).await, None);
        }
        assert_eq!(
            row_space(
                &mut anchor,
                crate::manifest::vault::projects::TASKS_TABLE,
                TASK
            )
            .await,
            Some(ctx.space),
            "the other rows republish"
        );
    });
}

/// Deleting the project of a channel bound to its own space ends the channel in that space in
/// either seal order, with an operation of the other space delivered between the two seals.
#[test]
fn a_project_deletion_ends_its_bound_channel_across_a_delivery_between_seals() {
    for project_first in [true, false] {
        block_on(async {
            let (mut anchor, mut members) = vault(312, 1).await;
            let mut member = members.pop().unwrap();
            let channel = channel_key("ended", &owner_id());
            create_held(&mut anchor, &channel).await;
            let (shared, _) = bind(&mut anchor, &channel, 0x41).await;
            let personal = anchor.ctx.clone();
            assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
            member.pull(&mut anchor).await;
            let space = enter(&mut anchor, &mut member, shared, 0x42).await;
            let channel_ctx = anchor.ctx.clone();
            assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
            member.pull(&mut anchor).await;
            assert_eq!(channels(&mut member).await, 1);

            // The other device edits the space sealed second, delivered between the seals.
            let (first, second) = match project_first {
                true => (personal.space, space),
                false => (space, personal.space),
            };
            member.enter(second);
            let edit = match project_first {
                true => format!(
                    "UPDATE chat_channels SET name = 'renamed' WHERE id = {}",
                    quoted(&channel)
                ),
                false => format!("UPDATE project_tasks SET title = 'Late' WHERE id = '{TASK}'"),
            };
            member.exec(&edit).await;
            assert!(member.seal().await.unwrap().invalid_rows.is_empty());

            anchor
                .exec(&format!("DELETE FROM projects WHERE id = '{PROJECT}'"))
                .await;
            anchor.enter(first);
            let report = anchor.seal().await.unwrap();
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            anchor.enter(second);
            anchor.pull(&mut member).await;
            let report = anchor.seal().await.unwrap();
            assert!(report.invalid_rows.is_empty(), "{report:?}");
            assert_eq!(anchor.count("SELECT COUNT(*) FROM sync_capture").await, 0);
            assert_eq!(channels(&mut anchor).await, 0);

            let personal_changes = space_changes(&mut anchor, &personal).await;
            assert!(
                personal_changes
                    .iter()
                    .any(|change| tombstones(change, PROJECTS_TABLE, PROJECT)),
                "project first {project_first}: the project space seals the project tombstone"
            );
            assert!(
                personal_changes
                    .iter()
                    .all(|change| change.table != CHANNELS_TABLE
                        && change.table != CONVERSATIONS_TABLE),
                "project first {project_first}: the project space carries no channel row"
            );
            let channel_changes = space_changes(&mut anchor, &channel_ctx).await;
            for (table, key) in held_rows(&channel) {
                assert!(
                    channel_changes
                        .iter()
                        .any(|change| tombstones(change, table, &key)),
                    "project first {project_first}: the channel space seals {key}'s tombstone"
                );
            }
            assert!(
                channel_changes.iter().all(|change| change
                    .cause
                    .as_ref()
                    .is_none_or(|cause| cause.table != PROJECTS_TABLE)),
                "project first {project_first}: no cause names the project"
            );

            pull_in(&mut member, &mut anchor, space).await;
            pull_in(&mut member, &mut anchor, personal.space).await;
            assert_eq!(
                channels(&mut member).await,
                0,
                "project first {project_first}"
            );
            member.check_invariants().await;
            anchor.check_invariants().await;
        });
    }
}

/// A device that holds both spaces and meets a project deletion before the bound channel's
/// tombstone leaves the channel to the deleter: the cascade does not hide it across the space
/// boundary, and an edit of the channel that reaches it afterwards seals no repair tombstone
/// into the channel space, whose context would cover that edit and drop its recovery entry.
#[test]
fn a_device_holding_both_spaces_seals_no_repair_for_a_cascade_from_another_space() {
    block_on(async {
        let (mut anchor, mut members) = vault(313, 1).await;
        let mut member = members.pop().unwrap();
        let channel = channel_key("hidden", &owner_id());
        create_held(&mut anchor, &channel).await;
        let (shared, _) = bind(&mut anchor, &channel, 0x43).await;
        let personal = anchor.ctx.space;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        member.pull(&mut anchor).await;
        let space = enter(&mut anchor, &mut member, shared, 0x44).await;
        let channel_ctx = anchor.ctx.clone();
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 1);

        // An edit of the channel waits on the anchor's log of the channel space while the
        // project deletion seals first and owes the channel's tombstone.
        anchor
            .exec(&format!(
                "UPDATE chat_channels SET name = 'renamed' WHERE id = {}",
                quoted(&channel)
            ))
            .await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        anchor.enter(personal);
        anchor
            .exec(&format!("DELETE FROM projects WHERE id = '{PROJECT}'"))
            .await;
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());

        member.enter(personal);
        member.pull(&mut anchor).await;
        assert_eq!(
            member
                .count(&format!(
                    "SELECT COUNT(*) FROM projects WHERE id = '{PROJECT}'"
                ))
                .await,
            0
        );
        assert_eq!(
            channels(&mut member).await,
            1,
            "a cascade never hides a row of another space"
        );
        let before = space_changes(&mut member, &channel_ctx).await.len();
        pull_in(&mut member, &mut anchor, space).await;
        assert_eq!(
            member
                .count("SELECT COUNT(*) FROM chat_channels WHERE name = 'renamed'")
                .await,
            1,
            "the edit applies to the shown channel"
        );
        assert!(member.seal().await.unwrap().invalid_rows.is_empty());
        let sealed = space_changes(&mut member, &channel_ctx).await;
        assert!(sealed.len() > before, "the edit arrived");
        assert!(
            sealed[before..]
                .iter()
                .all(|change| change.action != ChangeAction::Tombstone),
            "the other device seals no repair tombstone: {:?}",
            &sealed[before..]
        );

        // The deleter's owed tombstone ends the channel.
        anchor.enter(space);
        assert!(anchor.seal().await.unwrap().invalid_rows.is_empty());
        member.pull(&mut anchor).await;
        assert_eq!(channels(&mut member).await, 0);
        member.check_invariants().await;
        anchor.check_invariants().await;
    });
}

/// Delivers to `to` what `from` has in `space`.
async fn pull_in(to: &mut Replica, from: &mut Replica, space: SpaceId) {
    to.enter(space);
    from.enter(space);
    to.pull(from).await;
}

/// Whether `change` tombstones row `key` of `table`.
fn tombstones(change: &Change, table: TableId, key: &str) -> bool {
    change.table == table && change.row.as_str() == key && change.action == ChangeAction::Tombstone
}
