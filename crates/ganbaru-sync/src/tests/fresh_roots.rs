//! Fresh roots: a channel its person creates to share with chosen people is held back from
//! every seal on its device, binds into its child space before any of its rows sealed into the
//! parent space, and lands there on every replica, whether it saw the root, received the child
//! space's operations first, or met the bind while the proposer stayed offline. A bind of a root
//! that does not commit to the space's owner is refused and its rows stay held until released;
//! a later Create of the root in the parent, and a Create of the root in its space by anyone
//! but the person its key commits to, are judged the same way on every replica.

use ganbaru_sync_contracts::{
    AccessLevel, Change, ChildSpace, Content, Entry, Envelope, Header, HlcClock, Operation,
    ProposalRejection, RowKey, ScopeKind, ScopeRoot, SpaceId, SpaceMembership, VersionVector,
};

use super::block_on;
use super::containment::receive;
use super::people::guest;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{Replica, VAULT_ID, committed, owner_id, quoted, test_charter};
use super::seal_firewall::{Shared, row_space, sealed_create};
use crate::enforce::{CREATOR_KEY, Judge, Seen, Siblings};
use crate::manifest::vault::chat::{CHANNELS_TABLE, CONVERSATIONS_TABLE};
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

/// An operation of `member`'s writer in the parent space creating `change`, signed as if it
/// knew authorization revision `revision`.
async fn parent_create(member: &mut Replica, change: Change, revision: Option<u64>) -> Vec<u8> {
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
        content: Content::Changes(vec![change]),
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
            let bytes = parent_create(&mut writer, change, covered.then_some(revision)).await;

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
        let change = sealed_create(&mut anchor, &ctx, CHANNELS_TABLE, &channel).await;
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
