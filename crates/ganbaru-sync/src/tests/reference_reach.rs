//! Reference reach: a Chat channel reference in a child space names a channel of its own space
//! or of a shared space it descends from, and never one of a descendant, a sibling, or another
//! space. The sealing check and every replica judge with the same [`Judge`], whose ancestors
//! [`shared_ancestors`] reads from the signed charters.

use ganbaru_contacts::PersonKeyPair;
use ganbaru_sync_contracts::{
    Capabilities, Change, RowKey, ScopeKind, ScopeRoot, SignedCharter, SpaceId, SpaceKind,
    VersionVector, WriterId, sign_charter,
};

use super::block_on;
use super::projects::{PROJECT, project_sql};
use super::replica::{Replica, VAULT_ID, committed, quoted, test_charter};
use super::write_rules::{SALT, last_change};
use crate::enforce::{Denial, Judge, OUTSIDE_SPACE, Seen, Siblings};
use crate::manifest::vault::chat::{CHANNEL_TARGETS_TABLE, REFERENCES_TABLE};
use crate::scope::shared_ancestors;

const CREATED: &str = "2027-01-01T00:00:00.000Z";
/// A project of the owner that roots no space.
const ELSEWHERE: &str = "project-elsewhere";

/// SQL creating channel `name` with its conversation `conversation-{name}` under `project`.
fn channel_sql(name: &str, project: &str) -> String {
    let created = quoted(CREATED);
    format!(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-{name}', '{project}', 'channel', {created}, {created}, {created});
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('channel-{name}', '{project}', 'conversation-{name}', '{name}', {created},
                 {created});"
    )
}

/// The key of the reference `ref-{label}` `author` posts.
fn reference_key(label: &str, author: &str) -> String {
    committed(&format!("ref-{label}"), author)
}

/// SQL posting, as `author` in `conversation-{posted_in}`, a message whose reference
/// `ref-{label}` names `channel-{target}` and whose destination is `conversation-{destination}`.
fn reference_sql(
    author: &str,
    label: &str,
    posted_in: &str,
    target: &str,
    destination: &str,
) -> String {
    let created = quoted(CREATED);
    let item = committed(&format!("item-{label}"), author);
    let revision = format!("{item}:0");
    let reference = reference_key(label, author);
    format!(
        "INSERT INTO chat_conversation_items
            (id, conversation_id, reply_thread_id, item_kind, order_key, created_at)
         VALUES ('{item}', 'conversation-{posted_in}', NULL, 'message', 'c001', {created});
         INSERT INTO chat_communication_messages
            (item_id, author_participant_id, created_at, author_label_snapshot)
         VALUES ('{item}', '{author}', {created}, 'Founder');
         INSERT INTO chat_communication_message_revisions
            (id, message_item_id, normalized_markdown, created_at)
         VALUES ('{revision}', '{item}', '#{target}', {created});
         INSERT INTO chat_message_references
            (id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
             start_offset, end_offset, ordinal, created_at)
         VALUES ('{reference}', '{revision}', 'channel', '#{target}', '#{target}', 0, 2, 0,
                 {created});
         INSERT INTO chat_channel_reference_targets
            (reference_id, channel_id, source_conversation_id, destination_conversation_id)
         VALUES ('{reference}', 'channel-{target}', 'conversation-{target}',
                 'conversation-{destination}');
         UPDATE chat_communication_messages SET current_revision_id = '{revision}'
         WHERE item_id = '{item}';"
    )
}

/// The charter of a shared space founded by `founder` under `parent` at row `key` of `kind`.
fn charter(founder: &PersonKeyPair, parent: SpaceId, kind: ScopeKind, key: &str) -> SignedCharter {
    let mut charter = test_charter(founder, parent).charter;
    charter.kind = SpaceKind::Shared {
        parent,
        root: ScopeRoot {
            kind,
            key: RowKey::new(key).unwrap(),
        },
    };
    charter.space = charter.shared_space_id().unwrap();
    sign_charter(&charter, founder).unwrap()
}

/// Records the space of `charter` on `replica`, bound to its root.
async fn hold(replica: &mut Replica, charter: &SignedCharter) -> SpaceId {
    let SpaceKind::Shared { parent, root } = &charter.charter.kind else {
        panic!("a held space is shared");
    };
    let space = charter.charter.space;
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, created_at_ms, charter)
         VALUES (?, ?, 'shared', ?, 1, ?)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(VAULT_ID)
    .bind(parent.as_bytes().as_slice())
    .bind(charter.encode())
    .execute(&mut replica.conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(root.kind.as_str())
    .bind(root.key.as_str())
    .bind(space.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
    space
}

/// The spaces of the fixture: the shared project, a private channel under it, and a sibling
/// private channel under it.
struct Spaces {
    project: SpaceId,
    private: SpaceId,
    sibling: SpaceId,
}

/// The anchor holding a project with an open channel and two private channels, a project that
/// roots no space with its own channel, and the posts each case judges, sealed while personal,
/// and then the three spaces with their charters.
async fn fixture() -> (Replica, Spaces) {
    let mut anchor = Replica::anchor(0, SALT).await;
    let author = anchor.person.public_key().contact_id();
    let created = quoted(CREATED);
    let posts = [
        ("up", "private", "open", "private"),
        ("own", "private", "private", "private"),
        ("sibling", "private", "sibling", "private"),
        ("elsewhere", "private", "elsewhere", "private"),
        ("down", "open", "private", "open"),
        ("flat", "open", "open", "open"),
        ("moved", "private", "open", "open"),
    ]
    .map(|(label, posted_in, target, destination)| {
        reference_sql(&author, label, posted_in, target, destination)
    })
    .concat();
    anchor
        .exec(&format!(
            "{project}
             INSERT INTO projects (id, name, created_at, updated_at)
             VALUES ('{ELSEWHERE}', 'Elsewhere', {created}, {created});
             INSERT INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES ('{author}', 'human', 'Founder', {created}, {created});
             {open}{private}{sibling}{elsewhere}{posts}",
            project = project_sql(),
            open = channel_sql("open", PROJECT),
            private = channel_sql("private", PROJECT),
            sibling = channel_sql("sibling", PROJECT),
            elsewhere = channel_sql("elsewhere", ELSEWHERE),
        ))
        .await;
    anchor.seal().await.unwrap();
    let personal = anchor.ctx.space;
    let project_charter = charter(&anchor.person, personal, ScopeKind::Project, PROJECT);
    let project = hold(&mut anchor, &project_charter).await;
    let private_charter = charter(
        &anchor.person,
        project,
        ScopeKind::ChatChannel,
        "channel-private",
    );
    let private = hold(&mut anchor, &private_charter).await;
    let sibling_charter = charter(
        &anchor.person,
        project,
        ScopeKind::ChatChannel,
        "channel-sibling",
    );
    let sibling = hold(&mut anchor, &sibling_charter).await;
    (
        anchor,
        Spaces {
            project,
            private,
            sibling,
        },
    )
}

/// Why the channel reference target of post `label` is denied to its author, a member who may
/// comment in `space` and judged with the ancestors its charters give. The target is judged as
/// a replicated operation of another writer that creates the reference beside it and saw
/// nothing earlier, so the reference binds the target to its author whatever this replica
/// records of the space's writers.
async fn judged(anchor: &mut Replica, space: SpaceId, label: &str) -> Option<Denial> {
    let author = anchor.person.public_key().contact_id();
    let key = reference_key(label, &author);
    let changes: [Change; 2] = [
        last_change(anchor, REFERENCES_TABLE, &key).await,
        last_change(anchor, CHANNEL_TARGETS_TABLE, &key).await,
    ];
    let ancestors = shared_ancestors(&mut anchor.conn, space).await.unwrap();
    let context = VersionVector::default();
    Judge::member(space, anchor.person.public_key(), Capabilities::COMMENT)
        .with_ancestors(ancestors)
        .denies(
            &anchor.engine,
            &mut anchor.conn,
            &changes[1],
            Siblings::of(&changes),
            Seen::Operation {
                writer: WriterId::from_bytes([0x7e; 16]),
                seq: 1,
                context: &context,
            },
            true,
        )
        .await
        .unwrap()
}

#[test]
fn the_ancestors_of_a_space_are_the_shared_spaces_its_charters_descend_from() {
    block_on(async {
        let (mut anchor, spaces) = fixture().await;
        let personal = anchor.ctx.space;
        for (space, expected) in [
            (spaces.private, vec![spaces.project]),
            (spaces.sibling, vec![spaces.project]),
            (spaces.project, Vec::new()),
            (personal, Vec::new()),
        ] {
            assert_eq!(
                shared_ancestors(&mut anchor.conn, space).await.unwrap(),
                expected,
                "the personal space is never an ancestor"
            );
        }
    });
}

#[test]
fn a_child_space_references_a_channel_of_its_own_space_or_an_ancestor() {
    block_on(async {
        let (mut anchor, spaces) = fixture().await;
        assert_eq!(judged(&mut anchor, spaces.private, "up").await, None);
        assert_eq!(judged(&mut anchor, spaces.private, "own").await, None);
        assert_eq!(judged(&mut anchor, spaces.project, "flat").await, None);
    });
}

#[test]
fn no_space_references_a_descendant_a_sibling_or_another_space() {
    block_on(async {
        let (mut anchor, spaces) = fixture().await;
        for (space, label) in [
            (spaces.project, "down"),
            (spaces.private, "sibling"),
            (spaces.private, "elsewhere"),
            (spaces.sibling, "own"),
        ] {
            assert_eq!(
                judged(&mut anchor, space, label).await,
                Some(OUTSIDE_SPACE),
                "{label} in {space:?}"
            );
        }
    });
}

#[test]
fn the_destination_of_a_reference_stays_in_the_reference_space() {
    block_on(async {
        let (mut anchor, spaces) = fixture().await;
        assert_eq!(
            judged(&mut anchor, spaces.private, "moved").await,
            Some(OUTSIDE_SPACE)
        );
    });
}
