//! The space readers: scope to space, members with their level, and invitations of a space.

use super::fixtures::{NOW, World, person};
use crate::inbox::InvitationInbox;
use crate::join::JoinRecord;
use crate::space_read::{
    GrantSource, MemberStatus, ScopeState, invitations_of_space, members_of_space, scope_of_space,
    space_of_scope,
};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{AccessLevel, Capabilities, ScopeKind, SpaceId};
use sqlx::SqlitePool;

pub(super) async fn pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

pub(super) fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

pub(super) async fn insert_space(
    pool: &SqlitePool,
    id: SpaceId,
    kind: &str,
    parent: Option<SpaceId>,
    membership: &str,
) {
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms)
         VALUES (?, ?, ?, ?, ?, 0)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(format!("vault-{}", id.as_bytes()[0]))
    .bind(kind)
    .bind(parent.map(|parent| parent.as_bytes().to_vec()))
    .bind(membership)
    .execute(pool)
    .await
    .unwrap();
}

#[derive(Default)]
struct Row {
    owner: bool,
    direct: Option<(u32, Option<i64>)>,
    inherited: Option<(u32, Option<i64>)>,
    removed: Option<i64>,
}

async fn insert_person(pool: &SqlitePool, space: SpaceId, key: &PersonPublicKey, row: Row) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
             inherited_capabilities, inherited_expires_at_ms, admitted_revision, removed_revision)
         VALUES (?, ?, ?, ?, ?, ?, ?, 1, ?)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(row.owner))
    .bind(row.direct.map(|(bits, _)| i64::from(bits)))
    .bind(row.direct.and_then(|(_, end)| end))
    .bind(row.inherited.map(|(bits, _)| i64::from(bits)))
    .bind(row.inherited.and_then(|(_, end)| end))
    .bind(row.removed)
    .execute(pool)
    .await
    .unwrap();
}

const EDIT: u32 = Capabilities::COMMENT.bits()
    | Capabilities::EDIT_TASKS.bits()
    | Capabilities::EDIT_NOTES.bits();
const COMMENT: u32 = Capabilities::COMMENT.bits();

/// A personal space with one shared space under it.
async fn shared_pair(pool: &SqlitePool) -> SpaceId {
    insert_space(pool, space(1), "personal", None, "explicit").await;
    insert_space(pool, space(2), "shared", Some(space(1)), "explicit").await;
    space(2)
}

#[tokio::test]
async fn space_read_resolves_a_scope_to_its_space_with_state() {
    let pool = pool().await;
    let shared = shared_pair(&pool).await;
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', 'p1', ?, 'active', 1)",
    )
    .bind(shared.as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let found = space_of_scope(&pool, ScopeKind::Project, "p1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.space, shared);
    assert_eq!(found.state, ScopeState::Active);
    assert!(
        space_of_scope(&pool, ScopeKind::Project, "p2")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        space_of_scope(&pool, ScopeKind::NotesPage, "p1")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        scope_of_space(&pool, &shared).await.unwrap(),
        Some((ScopeKind::Project, "p1".to_string()))
    );
    assert_eq!(scope_of_space(&pool, &space(1)).await.unwrap(), None);
}

#[tokio::test]
async fn space_read_reports_a_pending_scope() {
    let pool = pool().await;
    let shared = shared_pair(&pool).await;
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state)
         VALUES ('notes_page', 'n1', ?, 'pending')",
    )
    .bind(shared.as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let found = space_of_scope(&pool, ScopeKind::NotesPage, "n1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.state, ScopeState::Pending);
}

#[tokio::test]
async fn space_read_lists_members_with_levels_sources_and_ends() {
    let pool = pool().await;
    insert_space(&pool, space(1), "personal", None, "explicit").await;
    insert_space(&pool, space(2), "shared", Some(space(1)), "explicit").await;
    insert_space(&pool, space(3), "shared", Some(space(2)), "inherit").await;
    let parent = space(2);
    let child = space(3);
    let keys: Vec<PersonPublicKey> = (0..8).map(|_| person().public_key()).collect();
    let [
        owner,
        direct,
        inherited,
        both,
        pending,
        expired,
        removed,
        viewer,
    ] = keys[..]
    else {
        unreachable!()
    };
    let rows = [
        (
            owner,
            Row {
                owner: true,
                ..Row::default()
            },
        ),
        (
            direct,
            Row {
                direct: Some((EDIT, Some(NOW + 1000))),
                ..Row::default()
            },
        ),
        (
            inherited,
            Row {
                inherited: Some((COMMENT, None)),
                ..Row::default()
            },
        ),
        (
            both,
            Row {
                direct: Some((COMMENT, None)),
                inherited: Some((EDIT, Some(NOW + 5))),
                ..Row::default()
            },
        ),
        (pending, Row::default()),
        (
            expired,
            Row {
                direct: Some((EDIT, Some(NOW - 1))),
                ..Row::default()
            },
        ),
        (
            removed,
            Row {
                direct: Some((EDIT, None)),
                removed: Some(4),
                ..Row::default()
            },
        ),
        (
            viewer,
            Row {
                direct: Some((0, None)),
                ..Row::default()
            },
        ),
    ];
    for (key, row) in rows {
        insert_person(&pool, child, &key, row).await;
    }

    let members = members_of_space(&pool, &child, NOW).await.unwrap();
    assert_eq!(members.len(), 8);
    assert_eq!(members[0].person, owner);
    let find =
        |key: &PersonPublicKey| *members.iter().find(|member| member.person == *key).unwrap();

    assert_eq!(find(&owner).level, Some(AccessLevel::Owner));
    assert_eq!(find(&owner).source, GrantSource::Owner);

    let direct_row = find(&direct);
    assert_eq!(direct_row.status, MemberStatus::Active);
    assert_eq!(direct_row.source, GrantSource::Direct);
    assert_eq!(direct_row.level, Some(AccessLevel::CanEdit));
    assert_eq!(direct_row.access_end_ms, Some(NOW + 1000));

    let inherited_row = find(&inherited);
    assert_eq!(inherited_row.source, GrantSource::Inherited { parent });
    assert_eq!(inherited_row.level, Some(AccessLevel::CanComment));

    let both_row = find(&both);
    assert_eq!(both_row.source, GrantSource::Inherited { parent });
    assert_eq!(both_row.level, Some(AccessLevel::CanEdit));
    assert_eq!(both_row.access_end_ms, Some(NOW + 5));

    assert_eq!(find(&pending).status, MemberStatus::Pending);
    let expired_row = find(&expired);
    assert_eq!(expired_row.status, MemberStatus::Expired);
    assert_eq!(expired_row.capabilities, Capabilities::NONE);
    assert_eq!(expired_row.level, None);
    let removed_row = find(&removed);
    assert_eq!(removed_row.status, MemberStatus::Removed);
    assert_eq!(removed_row.level, None);
    assert_eq!(find(&viewer).level, Some(AccessLevel::CanView));

    let later = members_of_space(&pool, &child, NOW + 10).await.unwrap();
    let both_later = later.iter().find(|member| member.person == both).unwrap();
    assert_eq!(both_later.source, GrantSource::Direct);
    assert_eq!(both_later.level, Some(AccessLevel::CanComment));
}

#[tokio::test]
async fn space_read_drops_unknown_capability_bits_from_the_effective_mask() {
    let pool = pool().await;
    let shared = shared_pair(&pool).await;
    let key = person().public_key();
    let row = Row {
        direct: Some((COMMENT | 1 << 20, None)),
        ..Row::default()
    };
    insert_person(&pool, shared, &key, row).await;
    let members = members_of_space(&pool, &shared, NOW).await.unwrap();
    assert_eq!(members[0].capabilities, Capabilities::COMMENT);
    assert_eq!(members[0].level, Some(AccessLevel::CanComment));
}

#[tokio::test]
async fn space_read_returns_nothing_for_an_unknown_space() {
    let pool = pool().await;
    assert!(
        members_of_space(&pool, &space(9), NOW)
            .await
            .unwrap()
            .is_empty()
    );
}

#[test]
fn space_read_filters_invitations_by_space() {
    let mut world = World::new();
    let issued = world.issue();
    let target = issued.invitation.invitation.space();
    let no_joins = std::iter::empty::<&JoinRecord>;
    let found = invitations_of_space(&target, &world.ledger, &InvitationInbox::new(), no_joins());
    assert_eq!(found.issued.len(), 1);
    assert!(found.received.is_empty());
    assert!(found.joins.is_empty());
    let other = invitations_of_space(
        &space(9),
        &world.ledger,
        &InvitationInbox::new(),
        no_joins(),
    );
    assert!(other.issued.is_empty());
}
