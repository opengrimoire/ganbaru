//! Scope capability checks, member change plans, the share, issue, stop, and transfer
//! decisions, the access view, and member row publishing against a migrated vault database.

use super::*;
use crate::collaboration::mailbox::{self, PersonMailbox};
use ganbaru_contacts::{PersonKeyPair, RelayAddress};
use ganbaru_db::test_support::migrated_memory_pool;
use ganbaru_sync_contracts::mailbox::MailboxId;

const NOW: i64 = 1_800_000_000_000;
const MANAGE: u32 = Capabilities::COMMENT.bits() | Capabilities::MANAGE_MEMBERS.bits();
const COMMENT: u32 = Capabilities::COMMENT.bits();

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

fn project(root: &str) -> ScopeTarget {
    ScopeTarget {
        kind: ScopeKind::Project,
        root_key: root.to_string(),
    }
}

async fn insert_space(pool: &SqlitePool, id: SpaceId, parent: Option<SpaceId>, anchored: bool) {
    let kind = if parent.is_some() {
        "shared"
    } else {
        "personal"
    };
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, ?, ?, ?, 'explicit', 0, 'anchor.desktop', ?)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(format!("vault-{}", id.as_bytes()[0]))
    .bind(kind)
    .bind(parent.map(|parent| parent.as_bytes().to_vec()))
    .bind(if anchored {
        "anchor.desktop"
    } else {
        "other.desktop"
    })
    .execute(pool)
    .await
    .unwrap();
}

async fn bind_scope(pool: &SqlitePool, root: &str, id: SpaceId, state: &str) {
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES ('project', ?, ?, ?, CASE WHEN ? = 'active' THEN 1 END)",
    )
    .bind(root)
    .bind(id.as_bytes().as_slice())
    .bind(state)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
}

#[derive(Default)]
struct Row {
    owner: bool,
    direct: Option<(u32, Option<i64>)>,
    removed: Option<i64>,
}

async fn insert_person(pool: &SqlitePool, id: SpaceId, key: &PersonPublicKey, row: Row) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, direct_expires_at_ms,
             admitted_revision, removed_revision)
         VALUES (?, ?, ?, ?, ?, 1, ?)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(row.owner))
    .bind(row.direct.map(|(bits, _)| i64::from(bits)))
    .bind(row.direct.and_then(|(_, end)| end))
    .bind(row.removed)
    .execute(pool)
    .await
    .unwrap();
}

/// A shared project `p1` owned by person 1, with a manager (2), a commenter (3), an expired
/// grant (4), and a removed person (5).
async fn shared_project(pool: &SqlitePool, anchored: bool) -> SpaceId {
    insert_space(pool, space(1), None, false).await;
    insert_space(pool, space(2), Some(space(1)), anchored).await;
    bind_scope(pool, "p1", space(2), "active").await;
    let owner = Row {
        owner: true,
        ..Row::default()
    };
    insert_person(pool, space(2), &person(1), owner).await;
    let manager = Row {
        direct: Some((MANAGE, None)),
        ..Row::default()
    };
    insert_person(pool, space(2), &person(2), manager).await;
    let commenter = Row {
        direct: Some((COMMENT, None)),
        ..Row::default()
    };
    insert_person(pool, space(2), &person(3), commenter).await;
    let expired = Row {
        direct: Some((MANAGE, Some(NOW - 1))),
        ..Row::default()
    };
    insert_person(pool, space(2), &person(4), expired).await;
    let removed = Row {
        direct: Some((MANAGE, None)),
        removed: Some(2),
        ..Row::default()
    };
    insert_person(pool, space(2), &person(5), removed).await;
    space(2)
}

async fn caller(pool: &SqlitePool, seed: u8, capability: Capabilities) -> Caller {
    require_capability(pool, &project("p1"), &person(seed), capability, NOW)
        .await
        .unwrap()
}

fn code(error: CollaborationError) -> &'static str {
    match error {
        CollaborationError::NotShareable(_) => "not_shareable",
        CollaborationError::NotShared(_) => "not_shared",
        CollaborationError::NotPermitted(_) => "not_permitted",
        CollaborationError::NoMailbox(_) => "no_mailbox",
        CollaborationError::MainDeviceWaiting(_) => "main_device_waiting",
        CollaborationError::HasChildSpaces(_) => "has_child_spaces",
        CollaborationError::NotChildSpace(_) => "not_child_space",
        CollaborationError::MembershipFixed(_) => "membership_fixed",
        CollaborationError::ChildSpacesClosed(_) => "child_spaces_closed",
        CollaborationError::Refused(_) => "refused",
        CollaborationError::InvalidRequest(_) => "invalid_request",
        _ => "other",
    }
}

#[tokio::test]
async fn require_capability_fails_closed_for_unshared_pending_and_absent_standing() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, true).await;
    let check = |root: &'static str, seed: u8, capability: Capabilities| {
        let pool = pool.clone();
        async move {
            require_capability(&pool, &project(root), &person(seed), capability, NOW)
                .await
                .map(|caller| caller.space)
                .map_err(code)
        }
    };
    assert_eq!(check("p9", 1, Capabilities::NONE).await, Err("not_shared"));
    insert_space(&pool, space(3), Some(space(1)), true).await;
    bind_scope(&pool, "p2", space(3), "pending").await;
    insert_person(
        &pool,
        space(3),
        &person(1),
        Row {
            owner: true,
            ..Row::default()
        },
    )
    .await;
    assert_eq!(check("p2", 1, Capabilities::NONE).await, Err("not_shared"));

    assert_eq!(check("p1", 1, Capabilities::MANAGE_SPACE).await, Ok(shared));
    assert_eq!(
        check("p1", 2, Capabilities::MANAGE_MEMBERS).await,
        Ok(shared)
    );
    assert_eq!(check("p1", 3, Capabilities::NONE).await, Ok(shared));
    assert_eq!(
        check("p1", 3, Capabilities::MANAGE_MEMBERS).await,
        Err("not_permitted")
    );
    assert_eq!(
        check("p1", 4, Capabilities::NONE).await,
        Err("not_permitted")
    );
    assert_eq!(
        check("p1", 5, Capabilities::NONE).await,
        Err("not_permitted")
    );
    assert_eq!(
        check("p1", 9, Capabilities::NONE).await,
        Err("not_permitted")
    );
}

#[tokio::test]
async fn access_changes_mirror_the_anchor_rules_and_stay_within_the_callers_access() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let manager = caller(&pool, 2, Capabilities::MANAGE_MEMBERS).await;
    let comment = Capabilities::COMMENT;

    let entry = plan_set_access(&manager, &person(3), Capabilities::NONE, Some(NOW + 1)).unwrap();
    assert_eq!(
        entry,
        Entry::PersonAccess(PersonAccess {
            person_key: person(3),
            capabilities: Capabilities::NONE,
            expires_at_ms: Some(NOW + 1),
        })
    );
    // An expired member may be granted again.
    assert!(plan_set_access(&manager, &person(4), comment, None).is_ok());
    let refused = |target: u8, capabilities: Capabilities| {
        plan_set_access(&manager, &person(target), capabilities, None).map_err(code)
    };
    assert_eq!(
        refused(2, comment).unwrap_err(),
        "not_permitted",
        "own access"
    );
    assert_eq!(refused(1, comment).unwrap_err(), "not_permitted", "owner");
    assert_eq!(refused(5, comment).unwrap_err(), "refused", "removed");
    assert_eq!(
        refused(9, comment).unwrap_err(),
        "refused",
        "never admitted"
    );
    assert_eq!(
        refused(3, Capabilities::MANAGE_SPACE).unwrap_err(),
        "not_permitted",
        "wider than the caller"
    );

    let commenter = caller(&pool, 3, Capabilities::NONE).await;
    assert_eq!(
        plan_set_access(&commenter, &person(4), comment, None).map_err(code),
        Err("not_permitted")
    );

    // A manager whose own access ends grants nothing that outlasts it.
    let mut ending = manager.clone();
    ending.member.access_end_ms = Some(NOW + 100);
    let until = |expires_at_ms: Option<i64>| {
        plan_set_access(&ending, &person(3), comment, expires_at_ms).map_err(code)
    };
    assert_eq!(until(None).unwrap_err(), "not_permitted", "no end");
    assert_eq!(
        until(Some(NOW + 101)).unwrap_err(),
        "not_permitted",
        "past the caller's end"
    );
    assert!(until(Some(NOW + 100)).is_ok());
}

#[tokio::test]
async fn removal_lets_anyone_leave_but_needs_manage_members_for_others_and_spares_the_owner() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let commenter = caller(&pool, 3, Capabilities::NONE).await;
    assert_eq!(
        plan_remove(&commenter, &person(3)).unwrap(),
        Entry::PersonRemove(PersonRemove {
            person_key: person(3)
        })
    );
    assert_eq!(
        plan_remove(&commenter, &person(4)).map_err(code),
        Err("not_permitted")
    );

    let manager = caller(&pool, 2, Capabilities::NONE).await;
    assert!(plan_remove(&manager, &person(4)).is_ok());
    assert_eq!(
        plan_remove(&manager, &person(1)).map_err(code),
        Err("not_permitted")
    );
    assert_eq!(
        plan_remove(&manager, &person(5)).map_err(code),
        Err("refused")
    );

    let owner = caller(&pool, 1, Capabilities::NONE).await;
    assert_eq!(
        plan_remove(&owner, &person(1)).map_err(code),
        Err("not_permitted")
    );
}

#[tokio::test]
async fn share_refuses_kinds_the_build_does_not_open_before_anything_else() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let runtime = SyncRuntime::default();
    let pages_only = ShareableScopes::for_tests(&[ScopeKind::NotesPage]);
    assert_eq!(
        share(
            &pool,
            &runtime,
            &project("p9"),
            &person(1),
            &pages_only,
            ChildSpaces::closed()
        )
        .await
        .map_err(code),
        Err("not_shareable")
    );
    assert_eq!(
        share(
            &pool,
            &runtime,
            &project("p1"),
            &person(1),
            &pages_only,
            ChildSpaces::closed()
        )
        .await
        .map_err(code),
        Err("not_shareable")
    );

    let open = ShareableScopes::for_tests(&[ScopeKind::Project]);
    assert_eq!(
        share(
            &pool,
            &runtime,
            &project("p1"),
            &person(1),
            &open,
            ChildSpaces::released()
        )
        .await
        .map_err(code),
        Err("refused")
    );
    assert_eq!(runtime.answer_queued_for_tests("none", Ok(())).0, 0);
}

#[tokio::test]
async fn a_share_the_pass_refuses_names_the_reason() {
    let pool = migrated_memory_pool().await;
    let runtime = SyncRuntime::default();
    let open = ShareableScopes::for_tests(&[ScopeKind::Project]);
    let refuse = async {
        loop {
            if runtime
                .answer_queued_for_tests("the root has rows it cannot restate", Ok(()))
                .0
                > 0
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };
    let target = project("p9");
    let founder = person(1);
    let (shared, ()) = tokio::join!(
        share(
            &pool,
            &runtime,
            &target,
            &founder,
            &open,
            ChildSpaces::released()
        ),
        refuse
    );
    match shared {
        Err(CollaborationError::Refused(reason)) => {
            assert!(reason.contains("cannot restate"), "{reason}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn issuing_needs_the_mailbox_device_and_the_invite_capability() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let runtime = SyncRuntime::default();
    let open = ShareableScopes::for_tests(&[ScopeKind::Project]);
    let commenter = PersonKeyPair::from_seed(&[3; 32]).unwrap();
    let owner = PersonKeyPair::from_seed(&[1; 32]).unwrap();
    let device = DeviceKeyPair::generate().unwrap().1;
    let issue = async |key: &PersonKeyPair| {
        let offer = InvitationOffer {
            target: project("p1"),
            invitee: person(7),
            title: "Shared".to_string(),
            capabilities: Capabilities::COMMENT,
            access_end_ms: None,
        };
        let inviter = InvitingDevice {
            person: key,
            device: &device,
            certificate: certificate(key, &device),
            endpoints: Vec::new(),
        };
        issue_invitation(&pool, &runtime, "vault-2", &offer, inviter, &open, NOW)
            .await
            .map_err(code)
    };
    assert_eq!(issue(&owner).await, Err("no_mailbox"));
    let created = PersonMailbox {
        relay: RelayAddress::parse("relay.example.org:7443").unwrap(),
        relay_pin: [9; 32],
        id: MailboxId::from_bytes([1; 16]),
        read_through: 0,
        seen: Vec::new(),
    };
    assert!(mailbox::insert(&pool, &created).await.unwrap());
    assert_eq!(issue(&commenter).await, Err("not_permitted"));
    assert_eq!(
        issue(&owner).await,
        Err("not_shared"),
        "a space with no log here is not issued for"
    );
}

/// A certificate `person` signs for `device`, as the issue command builds one.
fn certificate(person: &PersonKeyPair, device: &DeviceKeyPair) -> SignedDeviceCertificate {
    crate::collaboration::invitations::desktop_certificate(
        person,
        "anchor.desktop".to_string(),
        device,
        b"tls certificate",
        ganbaru_sync_contracts::EncryptionKeyPair::generate()
            .unwrap()
            .public_key(),
        NOW,
    )
    .unwrap()
}

#[tokio::test]
async fn only_the_owner_on_the_anchoring_device_stops_sharing() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, true).await;
    assert_eq!(
        stop_sharing_space(&pool, &project("p1"), &person(1), NOW)
            .await
            .unwrap(),
        shared
    );
    assert_eq!(
        stop_sharing_space(&pool, &project("p1"), &person(2), NOW)
            .await
            .map_err(code),
        Err("not_permitted")
    );
    insert_space(&pool, space(7), Some(shared), true).await;
    assert_eq!(
        stop_sharing_space(&pool, &project("p1"), &person(1), NOW)
            .await
            .unwrap(),
        shared,
        "a space inside it does not keep the project shared"
    );

    let elsewhere = migrated_memory_pool().await;
    shared_project(&elsewhere, false).await;
    assert_eq!(
        stop_sharing_space(&elsewhere, &project("p1"), &person(1), NOW)
            .await
            .map_err(code),
        Err("refused")
    );
}

#[tokio::test]
async fn transfer_refuses_a_space_with_child_spaces() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, true).await;
    let transfer = |own: u8, candidate: u8| {
        let pool = pool.clone();
        async move {
            transfer_ownership(&pool, &project("p1"), &person(own), &person(candidate), NOW)
                .await
                .map_err(code)
        }
    };
    assert_eq!(transfer(2, 3).await, Err("not_permitted"));
    assert_eq!(transfer(1, 1).await, Err("refused"));
    assert_eq!(transfer(1, 4).await, Err("refused"), "expired candidate");
    assert_eq!(
        transfer(1, 9).await,
        Err("refused"),
        "someone outside the space"
    );
    assert_eq!(transfer(1, 3).await, Ok(shared));
    insert_space(&pool, space(7), Some(shared), true).await;
    assert_eq!(transfer(1, 3).await, Err("has_child_spaces"));
}

#[tokio::test]
async fn member_rows_publish_once_per_active_space_and_follow_a_rename() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, true).await;
    let rows = "SELECT name FROM collaboration_space_members ORDER BY space_id";
    let names = |pool: SqlitePool| async move {
        sqlx::query_scalar::<_, String>(rows)
            .fetch_all(&pool)
            .await
            .unwrap()
    };

    assert!(
        publish_member_rows(&pool, &person(3), "  Ana  ", "", None, NOW)
            .await
            .unwrap()
    );
    assert_eq!(names(pool.clone()).await, vec!["Ana".to_string()]);
    assert!(
        !publish_member_rows(&pool, &person(3), "Ana", "", None, NOW)
            .await
            .unwrap(),
        "unchanged"
    );
    assert!(
        publish_member_rows(&pool, &person(3), "Ana B", "", None, NOW)
            .await
            .unwrap()
    );
    assert_eq!(names(pool.clone()).await, vec!["Ana B".to_string()]);
    let key: String = sqlx::query_scalar("SELECT sync_key FROM collaboration_space_members")
        .fetch_one(&pool)
        .await
        .unwrap();
    let expected = derived_key(
        MEMBER_KEY_PREFIX,
        &[&shared.to_hex(), &person(3).contact_id()],
    )
    .unwrap();
    assert_eq!(key, expected.as_str());

    // Expired, removed, and unknown people publish nothing, and neither does a blank name.
    for seed in [4, 5, 9] {
        assert!(
            !publish_member_rows(&pool, &person(seed), "Bo", "", None, NOW)
                .await
                .unwrap()
        );
    }
    assert!(
        !publish_member_rows(&pool, &person(2), "   ", "", None, NOW)
            .await
            .unwrap()
    );
    assert_eq!(names(pool.clone()).await.len(), 1);
    assert_eq!(
        member_name(&"x".repeat(50)).map(|name| name.len()),
        Some(40)
    );
}

#[tokio::test]
async fn member_rows_share_the_full_name_and_follow_its_changes() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let full_name = |pool: SqlitePool| async move {
        sqlx::query_scalar::<_, String>("SELECT full_name FROM collaboration_space_members")
            .fetch_one(&pool)
            .await
            .unwrap()
    };

    assert!(
        publish_member_rows(&pool, &person(3), "Ana", "", None, NOW)
            .await
            .unwrap()
    );
    assert_eq!(full_name(pool.clone()).await, "");
    assert!(
        publish_member_rows(&pool, &person(3), "Ana", " Ana\u{202E} López ", None, NOW)
            .await
            .unwrap()
    );
    assert_eq!(full_name(pool.clone()).await, "Ana López");
    assert!(
        !publish_member_rows(&pool, &person(3), "Ana", "Ana López", None, NOW)
            .await
            .unwrap(),
        "unchanged"
    );
    assert!(
        publish_member_rows(&pool, &person(3), "Ana", "", None, NOW)
            .await
            .unwrap(),
        "clearing the full name stops sharing it"
    );
    assert_eq!(full_name(pool.clone()).await, "");
    assert_eq!(member_full_name(&"x".repeat(60)).len(), 50);
}

#[tokio::test]
async fn the_access_view_resolves_people_and_shows_invitations_only_to_managers() {
    let pool = migrated_memory_pool().await;
    let shared = shared_project(&pool, true).await;
    assert_eq!(
        access_view(
            &pool,
            &project("p9"),
            &person(1),
            &PeopleSources::default(),
            &ShareableScopes::released(),
            ChildSpaces::closed(),
            NOW
        )
        .await
        .unwrap()
        .sharing,
        "private"
    );
    publish_member_rows(&pool, &person(3), "Ana", "", None, NOW)
        .await
        .unwrap();
    let people = people_sources(&pool, Some((person(1), "Owner".into())), Some(shared), NOW)
        .await
        .unwrap();

    let view = access_view(
        &pool,
        &project("p1"),
        &person(1),
        &people,
        &ShareableScopes::released(),
        ChildSpaces::closed(),
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(view.sharing, "shared");
    assert!(view.is_owner);
    let by_key = |seed: u8| {
        view.members
            .iter()
            .find(|member| member.person_key == person(seed).to_text())
            .unwrap()
    };
    assert_eq!(by_key(1).name.as_deref(), Some("Owner"));
    assert_eq!(by_key(1).name_source, "own");
    assert!(by_key(1).is_self);
    assert_eq!(by_key(3).name.as_deref(), Some("Ana"));
    assert_eq!(by_key(3).name_source, "member");
    assert_eq!(by_key(3).level, Some("can_comment"));
    assert_eq!(by_key(4).status, "expired");
    assert_eq!(by_key(5).status, "removed");
    assert_eq!(by_key(2).name, None);
    assert_eq!(by_key(2).hue, key_hue(&person(2)));

    let commenter = access_view(
        &pool,
        &project("p1"),
        &person(3),
        &people,
        &ShareableScopes::released(),
        ChildSpaces::closed(),
        NOW,
    )
    .await
    .unwrap();
    assert!(!commenter.is_owner);
    assert_eq!(commenter.own_capabilities, vec!["comment"]);
    assert!(commenter.invitations.is_empty());
    assert_eq!(
        access_view(
            &pool,
            &project("p1"),
            &person(5),
            &people,
            &ShareableScopes::released(),
            ChildSpaces::closed(),
            NOW
        )
        .await
        .map_err(code),
        Err("not_permitted")
    );
}

/// A child space `p2` (space 3) of the shared project `p1`, owned by person 1, in which person
/// 3 holds the comment capability inherited from the parent.
async fn child_project(pool: &SqlitePool) {
    insert_space(pool, space(3), Some(space(2)), false).await;
    bind_scope(pool, "p2", space(3), "active").await;
    let owner = Row {
        owner: true,
        ..Row::default()
    };
    insert_person(pool, space(3), &person(1), owner).await;
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, inherited_capabilities, admitted_revision)
         VALUES (?, ?, 0, ?, 1)",
    )
    .bind(space(3).as_bytes().as_slice())
    .bind(person(3).as_bytes().as_slice())
    .bind(i64::from(COMMENT))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn the_access_view_reports_a_child_space_its_mode_its_anchor_and_where_grants_come_from() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    child_project(&pool).await;
    let people = PeopleSources::default();
    let view = |root: &'static str| {
        let pool = pool.clone();
        let people = people.clone();
        async move {
            access_view(
                &pool,
                &project(root),
                &person(1),
                &people,
                &ShareableScopes::released(),
                ChildSpaces::closed(),
                NOW,
            )
            .await
            .unwrap()
        }
    };

    let parent = view("p1").await;
    assert!(!parent.is_child && !parent.restricted && parent.anchored_here);
    let child = view("p2").await;
    assert!(child.is_child && child.restricted && !child.anchored_here);
    let inherited = |view: &ScopeAccessView| {
        let member = view
            .members
            .iter()
            .find(|member| member.person_key == person(3).to_text())
            .unwrap();
        (member.source, member.parent_title.clone())
    };
    assert_eq!(
        inherited(&child),
        ("inherited", None),
        "a parent this vault holds no root row of has no title"
    );

    sqlx::query(
        "INSERT INTO projects (id, name, created_at, updated_at)
         VALUES ('p1', 'Launch', '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let child = view("p2").await;
    assert_eq!(inherited(&child), ("inherited", Some("Launch".to_string())));
    let owner = child.members.iter().find(|member| member.is_self).unwrap();
    assert_eq!(
        (owner.source, owner.parent_title.as_deref()),
        ("owner", None)
    );
    let wire = serde_json::to_value(&child).unwrap();
    assert_eq!(wire["isChild"], true);
    assert_eq!(wire["restricted"], true);
    assert_eq!(wire["anchoredHere"], false);
    assert_eq!(wire["childSpacesOpen"], false);
    let wired = wire["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["personKey"] == person(3).to_text().as_str())
        .unwrap();
    assert_eq!(wired["source"], "inherited");
    assert_eq!(wired["parentTitle"], "Launch");

    sqlx::query("UPDATE sync_spaces SET membership = 'inherit' WHERE space_id = ?")
        .bind(space(3).as_bytes().as_slice())
        .execute(&pool)
        .await
        .unwrap();
    let following = view("p2").await;
    assert!(following.is_child && !following.restricted);
}

#[tokio::test]
async fn restricting_keeps_a_child_in_its_founded_mode_and_refuses_what_is_not_a_child() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    child_project(&pool).await;
    let runtime = SyncRuntime::default();
    let open = ShareableScopes::for_tests(&[ScopeKind::Project]);
    let set = |root: &'static str, restricted: bool, seed: u8| {
        let pool = pool.clone();
        let runtime = &runtime;
        let open = &open;
        async move {
            set_restricted(
                &pool,
                runtime,
                &project(root),
                restricted,
                &person(seed),
                open,
                ChildSpaces::released(),
            )
            .await
            .map_err(code)
        }
    };

    assert_eq!(set("p2", true, 1).await, Ok(()), "already restricted");
    assert_eq!(set("p2", false, 1).await, Err("membership_fixed"));
    assert_eq!(set("p2", true, 3).await, Err("not_permitted"));
    assert_eq!(set("p1", true, 1).await, Err("not_child_space"));
    assert_eq!(
        set("p9", true, 1).await,
        Err("not_child_space"),
        "a scope in no shared space has no parent to follow"
    );
    assert_eq!(
        set_restricted(
            &pool,
            &runtime,
            &project("p9"),
            true,
            &person(1),
            &ShareableScopes::for_tests(&[ScopeKind::NotesPage]),
            ChildSpaces::closed()
        )
        .await
        .map_err(code),
        Err("not_shareable")
    );
    insert_space(&pool, space(4), Some(space(2)), true).await;
    bind_scope(&pool, "p8", space(4), "pending").await;
    assert_eq!(set("p8", true, 1).await, Err("refused"));
    assert_eq!(runtime.answer_queued_for_tests("none", Ok(())).0, 0);
}

#[test]
fn requests_with_unknown_kinds_capabilities_or_keys_are_refused() {
    let request = |kind: &str, root: &str| ScopeRequest {
        kind: kind.to_string(),
        root_key: root.to_string(),
    };
    assert!(ScopeTarget::parse(&request("project", "p1")).is_ok());
    assert!(ScopeTarget::parse(&request("notes_page", "n1")).is_ok());
    assert!(ScopeTarget::parse(&request("vault", "p1")).is_err());
    assert!(ScopeTarget::parse(&request("project", "")).is_err());
    assert!(ScopeTarget::parse(&request("project", &"k".repeat(129))).is_err());
    assert_eq!(
        parse_capabilities(&["comment".into(), "invite".into()]).unwrap(),
        Capabilities::COMMENT.union(Capabilities::INVITE)
    );
    assert!(parse_capabilities(&["owner".into()]).is_err());
    assert!(parse_person_key("not a key").is_err());
    assert!(parse_access_end(Some("2020-01-01T00:00:00Z"), NOW).is_err());
    assert_eq!(
        parse_access_end(Some("2030-01-01T00:00:00Z"), NOW).unwrap(),
        Some(1_893_456_000_000)
    );
}

#[test]
fn a_scope_holding_rows_of_others_is_named_in_the_view_and_refused_with_its_own_code() {
    assert_eq!(
        serde_json::to_value(ShareBlock::HoldsOthersRows).unwrap(),
        "holds_others_rows"
    );
    let refusal = serde_json::to_value(ShareBlock::HoldsOthersRows.refusal()).unwrap();
    assert_eq!(refusal["code"], "holds_others_rows", "{refusal}");
}

/// Founding a child space takes the parent's owner: a member who holds the manage space
/// capability in the parent is refused before anything reaches the sync pass.
#[tokio::test]
async fn a_member_who_manages_the_parent_but_does_not_own_it_founds_no_child() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let space_manager = Row {
        direct: Some((
            Capabilities::MANAGE_SPACE.bits() | Capabilities::MANAGE_MEMBERS.bits(),
            None,
        )),
        ..Row::default()
    };
    insert_person(&pool, space(2), &person(6), space_manager).await;
    let table = Engine::vault()
        .manifest()
        .table_named("notes_folders")
        .expect("notes folders table")
        .id;
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state) VALUES (?, 'f1', ?, 'live')",
    )
    .bind(i64::from(table.0))
    .bind(space(2).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let folder = ganbaru_sync_contracts::ScopeRoot {
        kind: ScopeKind::NotesFolder,
        key: ganbaru_sync_contracts::RowKey::new("f1").unwrap(),
    };
    let found = |seed: u8| {
        let pool = pool.clone();
        let folder = folder.clone();
        async move {
            founding(
                &pool,
                &folder,
                &person(seed),
                SpaceMembership::Inherit,
                ChildSpaces::released(),
                NOW,
            )
            .await
            .unwrap()
        }
    };

    assert!(
        require_capability(
            &pool,
            &project("p1"),
            &person(6),
            Capabilities::MANAGE_SPACE,
            NOW
        )
        .await
        .is_ok(),
        "the member holds the manage space capability"
    );
    assert_eq!(found(6).await.err(), Some(ShareBlock::NotParentOwner));
    assert_eq!(found(2).await.err(), Some(ShareBlock::NotParentOwner));
    assert_eq!(
        found(3).await.err(),
        Some(ShareBlock::NotParentOwner),
        "a plain member is refused as well"
    );
    assert_eq!(
        found(1).await.map(|parent| parent.is_some()),
        Err(ShareBlock::HoldsOthersRows),
        "the owner on the anchor passes the owner and anchor checks and reaches the row check, \
         which refuses the folder row because it records no creator"
    );
}

/// The owner of a parent this device does not anchor founds no child here: the child's bind is
/// an entry only the parent's anchor signs.
#[tokio::test]
async fn the_owner_founds_no_child_of_a_parent_another_device_anchors() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, false).await;
    let table = Engine::vault()
        .manifest()
        .table_named("notes_folders")
        .expect("notes folders table")
        .id;
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state) VALUES (?, 'f1', ?, 'live')",
    )
    .bind(i64::from(table.0))
    .bind(space(2).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let folder = ganbaru_sync_contracts::ScopeRoot {
        kind: ScopeKind::NotesFolder,
        key: ganbaru_sync_contracts::RowKey::new("f1").unwrap(),
    };
    let found = founding(
        &pool,
        &folder,
        &person(1),
        SpaceMembership::Inherit,
        ChildSpaces::released(),
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(found.err(), Some(ShareBlock::ParentAnchoredElsewhere));
}

/// A conversation is shared only as a child of the shared project it lives in: a personal one
/// founds no top-level space, while a personal channel does and a conversation in a shared
/// project reaches the parent checks.
#[tokio::test]
async fn a_personal_conversation_founds_no_space_of_its_own() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, false).await;
    let root = |kind: ScopeKind, key: &str| ganbaru_sync_contracts::ScopeRoot {
        kind,
        key: ganbaru_sync_contracts::RowKey::new(key).unwrap(),
    };
    let found = |root: ganbaru_sync_contracts::ScopeRoot| {
        let pool = pool.clone();
        async move {
            founding(
                &pool,
                &root,
                &person(1),
                SpaceMembership::Inherit,
                ChildSpaces::released(),
                NOW,
            )
            .await
            .unwrap()
        }
    };

    assert_eq!(
        found(root(ScopeKind::ChatConversation, "personal-conversation"))
            .await
            .err(),
        Some(ShareBlock::NotShareable)
    );
    assert!(
        matches!(
            found(root(ScopeKind::ChatChannel, "personal-channel")).await,
            Ok(None)
        ),
        "a personal channel founds a top-level space"
    );
    let table = Engine::vault()
        .manifest()
        .table_named("chat_conversations")
        .expect("chat conversations table")
        .id;
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state)
         VALUES (?, 'shared-conversation', ?, 'live')",
    )
    .bind(i64::from(table.0))
    .bind(space(2).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        found(root(ScopeKind::ChatConversation, "shared-conversation"))
            .await
            .err(),
        Some(ShareBlock::ParentAnchoredElsewhere),
        "a conversation in a shared project reaches the parent checks"
    );
}

fn person_key(seed: u8) -> PersonKeyPair {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap()
}

/// The card `seed`'s person signs with `nonce`, named `name`, at `issued_at_ms`.
fn signed_card(seed: u8, name: &str, nonce: u8, issued_at_ms: i64) -> SignedCard {
    let key = person_key(seed);
    ganbaru_contacts::sign_card(
        &ganbaru_contacts::ContactCard {
            public_key: key.public_key(),
            display_name: name.to_string(),
            color: 4,
            full_name: String::new(),
            nonce: [nonce; 16],
            endpoint_hint: String::new(),
            coordinator_fingerprint: None,
            encryption_key: key.encryption_key_pair().public_key(),
            mailbox: None,
            issued_at_ms,
        },
        &key,
    )
    .unwrap()
}

async fn stored_card(pool: &SqlitePool, seed: u8) -> String {
    sqlx::query_scalar("SELECT card FROM collaboration_space_members WHERE person_id = ?")
        .bind(person(seed).contact_id())
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn store_card(pool: &SqlitePool, seed: u8, card: &str) {
    sqlx::query("UPDATE collaboration_space_members SET card = ? WHERE person_id = ?")
        .bind(card)
        .bind(person(seed).contact_id())
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn member_rows_publish_the_signed_card_and_skip_a_new_signing_time() {
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    let first = signed_card(3, "Ana", 1, NOW);
    assert!(
        publish_member_rows(&pool, &person(3), "Ana", "", Some(&first), NOW)
            .await
            .unwrap()
    );
    assert_eq!(stored_card(&pool, 3).await, first.text());

    let resigned = signed_card(3, "Ana", 1, NOW + 60_000);
    assert!(
        !publish_member_rows(&pool, &person(3), "Ana", "", Some(&resigned), NOW)
            .await
            .unwrap(),
        "a card that differs only in its signing time seals nothing"
    );
    assert!(
        !publish_member_rows(&pool, &person(3), "Ana", "", None, NOW)
            .await
            .unwrap(),
        "a device without the person key keeps the published card"
    );
    assert_eq!(stored_card(&pool, 3).await, first.text());

    let rotated = signed_card(3, "Ana", 2, NOW + 60_000);
    assert!(
        publish_member_rows(&pool, &person(3), "Ana", "", Some(&rotated), NOW)
            .await
            .unwrap(),
        "a rotated nonce is republished, so requests echo the current one"
    );
    assert_eq!(stored_card(&pool, 3).await, rotated.text());

    let stolen = signed_card(2, "Bo", 1, NOW);
    store_card(&pool, 3, &stolen.text()).await;
    assert!(
        publish_member_rows(&pool, &person(3), "Ana", "", Some(&rotated), NOW)
            .await
            .unwrap(),
        "a card of another key in the own row is replaced"
    );
    assert_eq!(stored_card(&pool, 3).await, rotated.text());
}

#[test]
fn a_device_without_the_mailbox_keeps_a_card_that_names_it() {
    let own = person(3);
    let mut with_mailbox = signed_card(3, "Ana", 1, NOW).card;
    with_mailbox.mailbox = Some(ganbaru_contacts::CardMailbox {
        relay_address: RelayAddress::parse("relay.example.org:443").unwrap(),
        relay_pin: [5; 32],
        mailbox_id: [6; 16],
    });
    with_mailbox.endpoint_hint = "192.168.1.20:43821".to_string();
    let stored = ganbaru_contacts::sign_card(&with_mailbox, &person_key(3))
        .unwrap()
        .text();
    let fresh = signed_card(3, "Ana", 1, NOW + 1);
    assert_eq!(
        published_card_text(&stored, &own, Some(&fresh)),
        stored,
        "same nonce and profile"
    );
    let renamed = signed_card(3, "Ana B", 1, NOW + 1);
    assert_eq!(
        published_card_text(&stored, &own, Some(&renamed)),
        renamed.text(),
        "a profile change is republished"
    );
    assert_eq!(
        published_card_text(
            &fresh.text(),
            &own,
            Some(&ganbaru_contacts::decode_card_text(&stored).unwrap())
        ),
        stored,
        "the device that polls the mailbox replaces a card without it"
    );
}

#[tokio::test]
async fn a_member_card_is_read_only_when_it_verifies_for_an_active_member() {
    use crate::collaboration::member_cards::member_card_of;
    let pool = migrated_memory_pool().await;
    shared_project(&pool, true).await;
    for seed in [3, 4] {
        let card = signed_card(seed, "Ana", 1, NOW);
        publish_member_rows(&pool, &person(seed), "Ana", "", Some(&card), NOW)
            .await
            .unwrap();
    }
    let read = |seed: u8| {
        let pool = pool.clone();
        async move { member_card_of(&pool, &person(seed), NOW).await.unwrap() }
    };
    assert_eq!(read(3).await, Some(signed_card(3, "Ana", 1, NOW)));
    assert_eq!(read(4).await, None, "an expired member publishes nothing");
    assert_eq!(read(2).await, None, "no row");

    store_card(&pool, 3, &signed_card(2, "Bo", 1, NOW).text()).await;
    assert_eq!(read(3).await, None, "a card for another key is ignored");

    let mut tampered = signed_card(3, "Ana", 1, NOW).bytes;
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    store_card(&pool, 3, &ganbaru_contacts::encode_card_text(&tampered)).await;
    assert_eq!(
        read(3).await,
        None,
        "a card with a bad signature is ignored"
    );
}

#[tokio::test]
async fn a_request_sent_from_a_member_card_reaches_its_person() {
    use crate::collaboration::member_cards::member_card_of;
    use crate::contacts::requests::{PeerReply, receive_request};
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ganbaru_people::identity::LocalIdentity;

    let requester_vault = migrated_memory_pool().await;
    shared_project(&requester_vault, true).await;
    let published = signed_card(3, "Ana", 8, NOW);
    publish_member_rows(
        &requester_vault,
        &person(3),
        "Ana",
        "",
        Some(&published),
        NOW,
    )
    .await
    .unwrap();
    let recipient_card = member_card_of(&requester_vault, &person(3), NOW)
        .await
        .unwrap()
        .expect("the member card");

    let requester = person_key(2);
    let request_id = "contact-member";
    let signature = requester.sign(&ganbaru_contacts::request_signature_payload(
        &recipient_card.card.nonce,
        request_id,
    ));
    let recipient_vault = migrated_memory_pool().await;
    let recipient = LocalIdentity {
        public_key: person(3),
        card_nonce: Some([8; 16]),
        card_revision: 1,
        key: None,
    };
    let reply = receive_request(
        &recipient_vault,
        &recipient,
        ganbaru_people::store::now(),
        &ganbaru_contacts::encode_nonce(&recipient_card.card.nonce),
        &signed_card(2, "Bo", 1, NOW).text(),
        request_id,
        &URL_SAFE_NO_PAD.encode(signature),
    )
    .await
    .unwrap();
    assert_eq!(
        reply,
        PeerReply::Received {
            request_id: request_id.to_string()
        }
    );
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contact_requests
         WHERE direction = 'received' AND state = 'pending' AND public_key = ?",
    )
    .bind(requester.public_key().to_text())
    .fetch_one(&recipient_vault)
    .await
    .unwrap();
    assert_eq!(stored, 1, "the recipient holds the request to answer");
}

#[tokio::test]
async fn a_scope_names_the_project_it_belongs_to_with_its_picture() {
    let pool = migrated_memory_pool().await;
    sqlx::query(
        "INSERT INTO projects (id, name, color, icon_name, icon_enabled)
         VALUES ('p1', 'Garden', 12, 'sprout', 1);
         INSERT INTO notes_folders (id, project_id, name) VALUES ('folder', 'p1', 'Plans');
         INSERT INTO notes_pages (id, project_id, title) VALUES ('page', 'p1', 'Beds');
         INSERT INTO notes_pages (id, title) VALUES ('loose', 'Loose');",
    )
    .execute(&pool)
    .await
    .unwrap();
    let garden = ScopeProjectView {
        name: "Garden".to_string(),
        picture: ChatProjectPictureRead {
            color: Some(12),
            icon_name: Some("sprout".to_string()),
            icon_shown: true,
            image: None,
        },
    };
    for (kind, root) in [
        (ScopeKind::Project, "p1"),
        (ScopeKind::NotesFolder, "folder"),
        (ScopeKind::NotesPage, "page"),
    ] {
        assert_eq!(
            scope_project(&pool, kind, root).await.unwrap(),
            Some(garden.clone()),
            "{kind:?}"
        );
    }
    for (kind, root) in [
        (ScopeKind::NotesPage, "loose"),
        (ScopeKind::NotesPage, "missing"),
        (ScopeKind::Project, "missing"),
        (ScopeKind::ChatChannel, "missing"),
        (ScopeKind::ChatConversation, "missing"),
    ] {
        assert_eq!(
            scope_project(&pool, kind, root).await.unwrap(),
            None,
            "{kind:?} {root}"
        );
    }
}
