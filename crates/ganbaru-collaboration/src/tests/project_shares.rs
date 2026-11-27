//! The earlier shares inside a project and what a whole-project share does to each.

use super::fixtures::person;
use crate::project_shares::{Adoption, earlier_shares_in_project, earlier_shares_up_to};
use crate::space_read::SpaceReadError;
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::{ScopeKind, SpaceId};
use sqlx::SqlitePool;

async fn pool() -> SqlitePool {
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

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

const PERSONAL: u8 = 1;

/// Two projects. In `project-a`: folder `folder-a` with page `page-top`, its subpage
/// `page-sub` under a child page block, channel `channel-a`, and two pages whose row page
/// parents loop. In `project-b`: page `page-b`.
async fn insert_projects(pool: &SqlitePool) {
    sqlx::raw_sql(
        "INSERT INTO projects (id, name, icon) VALUES
            ('project-a', 'Project A', 'lucide:folder'),
            ('project-b', 'Project B', 'lucide:folder');
         INSERT INTO notes_folders (id, project_id, name) VALUES ('folder-a', 'project-a', 'Research');
         INSERT INTO notes_pages (id, parent_type, folder_id, title)
         VALUES ('page-top', 'workspace', 'folder-a', 'Plan');
         INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, text, plain_text, order_key)
         VALUES ('page-sub', 'page-top', 'page_id', 'page-top', 'child_page', '{\"title\":\"Guest notes\"}', '', 'a0');
         INSERT INTO notes_pages (id, parent_type, child_block_id, title)
         VALUES ('page-sub', 'page_id', 'page-sub', 'Guest notes');
         INSERT INTO notes_pages (id, parent_type, project_id, title)
         VALUES ('page-loop-a', 'workspace', 'project-a', 'Loop A'),
                ('page-loop-b', 'workspace', 'project-a', 'Loop B'),
                ('page-closed', 'workspace', 'project-a', 'Closed'),
                ('page-inner', 'workspace', 'project-a', 'Inner');
         UPDATE notes_pages SET project_id = NULL, parent_row_page_id = 'page-loop-b' WHERE id = 'page-loop-a';
         UPDATE notes_pages SET project_id = NULL, parent_row_page_id = 'page-loop-a' WHERE id = 'page-loop-b';
         INSERT INTO notes_pages (id, parent_type, project_id, title)
         VALUES ('page-b', 'workspace', 'project-b', 'Other');
         INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES ('conversation-a', 'project-a', 'channel', '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z');
         INSERT INTO chat_channels (id, project_id, conversation_id, name, created_at, updated_at)
         VALUES ('channel-a', 'project-a', 'conversation-a', 'design', '2027-01-01T00:00:00.000Z', '2027-01-01T00:00:00.000Z');"
    )
    .execute(pool)
    .await
    .unwrap();
}

/// A space and its scope: `parent` names the parent space, `anchored` whether this device
/// anchors it, `state` whether it is active or closed.
struct SpaceRow<'a> {
    tag: u8,
    parent: u8,
    kind: &'a str,
    root: &'a str,
    anchored: bool,
    state: &'a str,
}

async fn insert_space(pool: &SqlitePool, row: SpaceRow<'_>) {
    let anchor = if row.anchored { "desk" } else { "laptop" };
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, membership, state, created_at_ms,
             anchor_device_id, local_device_id)
         VALUES (?, ?, 'shared', ?, 'explicit', ?, 0, ?, 'desk')",
    )
    .bind(space(row.tag).as_bytes().as_slice())
    .bind(format!("vault-{}", row.tag))
    .bind(space(row.parent).as_bytes().as_slice())
    .bind(row.state)
    .bind(anchor)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(row.kind)
    .bind(row.root)
    .bind(space(row.tag).as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_person(pool: &SqlitePool, tag: u8, key: &PersonPublicKey, owner: bool) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
         VALUES (?, ?, ?, ?, 1)",
    )
    .bind(space(tag).as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(owner))
    .bind((!owner).then_some(1_i64))
    .execute(pool)
    .await
    .unwrap();
}

/// The earlier shares of `project-a` are the top-level spaces rooted inside it, found through
/// a folder, a child page block, and a channel. A project space, a child of it or of an earlier
/// share, a closed share, a share in another project, and a root whose parents loop are not. A
/// share with child spaces of its own stays as it is.
#[tokio::test]
async fn project_lists_the_earlier_shares_inside_it() {
    let pool = pool().await;
    insert_projects(&pool).await;
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, membership, created_at_ms)
         VALUES (?, 'vault-personal', 'personal', 'explicit', 0)",
    )
    .bind(space(PERSONAL).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    let rows = [
        (2, PERSONAL, "notes_page", "page-sub", true, "active"),
        (3, PERSONAL, "chat_channel", "channel-a", false, "active"),
        (4, PERSONAL, "notes_page", "page-b", true, "active"),
        (5, PERSONAL, "project", "project-a", true, "active"),
        (6, 5, "notes_page", "page-top", true, "active"),
        (7, PERSONAL, "notes_folder", "folder-a", true, "active"),
        (9, 7, "notes_page", "page-inner", true, "active"),
        (10, PERSONAL, "notes_page", "page-closed", true, "closed"),
        (8, PERSONAL, "notes_page", "page-loop-a", true, "active"),
    ];
    for (tag, parent, kind, root, anchored, state) in rows {
        insert_space(
            &pool,
            SpaceRow {
                tag,
                parent,
                kind,
                root,
                anchored,
                state,
            },
        )
        .await;
    }
    let owner = person().public_key();
    let guest = person().public_key();
    let stranger = person().public_key();
    for tag in [2, 3, 7] {
        insert_person(&pool, tag, &owner, true).await;
    }
    insert_person(&pool, 2, &guest, false).await;

    let shares = earlier_shares_in_project(&pool, "project-a", &owner)
        .await
        .unwrap();
    let listed: Vec<(ScopeKind, &str, SpaceId, &str, u64)> = shares
        .iter()
        .map(|share| {
            (
                share.kind,
                share.root_key.as_str(),
                share.space,
                share.title.as_str(),
                share.others,
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (ScopeKind::ChatChannel, "channel-a", space(3), "design", 0),
            (ScopeKind::NotesFolder, "folder-a", space(7), "Research", 0),
            (ScopeKind::NotesPage, "page-sub", space(2), "Guest notes", 1),
        ]
    );
    let none: [(ScopeKind, String); 0] = [];
    assert_eq!(shares[0].adoption(&none), Adoption::AnchoredElsewhere);
    assert_eq!(shares[1].adoption(&none), Adoption::HasChildSpaces);
    assert_eq!(shares[2].adoption(&none), Adoption::Inherit);
    let restricted = [(ScopeKind::NotesPage, "page-sub".to_string())];
    assert_eq!(shares[2].adoption(&restricted), Adoption::Restricted);
    let mismatched = [(ScopeKind::NotesFolder, "page-sub".to_string())];
    assert_eq!(shares[2].adoption(&mismatched), Adoption::Inherit);

    let theirs = earlier_shares_in_project(&pool, "project-a", &stranger)
        .await
        .unwrap();
    assert_eq!(theirs.len(), 3);
    assert!(
        theirs
            .iter()
            .all(|share| share.adoption(&none) == Adoption::NotOwner)
    );
    let other = earlier_shares_in_project(&pool, "project-b", &owner)
        .await
        .unwrap();
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].root_key, "page-b");
    assert!(
        earlier_shares_in_project(&pool, "project-missing", &owner)
            .await
            .unwrap()
            .is_empty()
    );
}

/// A project in a vault without shared spaces has no earlier shares.
#[tokio::test]
async fn project_without_shared_spaces_lists_no_earlier_shares() {
    let pool = pool().await;
    insert_projects(&pool).await;
    assert!(
        earlier_shares_in_project(&pool, "project-a", &person().public_key())
            .await
            .unwrap()
            .is_empty()
    );
}

/// The cap counts the project's own earlier shares: shares in other projects that sort first never
/// push them out, and a project holding more than the cap is refused instead of listed in part.
#[tokio::test]
async fn the_earlier_share_cap_counts_only_the_project_and_refuses_past_it() {
    let pool = pool().await;
    insert_projects(&pool).await;
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, membership, created_at_ms)
         VALUES (?, 'vault-personal', 'personal', 'explicit', 0)",
    )
    .bind(space(PERSONAL).as_bytes().as_slice())
    .execute(&pool)
    .await
    .unwrap();
    for (tag, root) in [(4, "page-b"), (2, "page-sub")] {
        insert_space(
            &pool,
            SpaceRow {
                tag,
                parent: PERSONAL,
                kind: "notes_page",
                root,
                anchored: true,
                state: "active",
            },
        )
        .await;
    }
    let owner = person().public_key();
    let listed = earlier_shares_up_to(&pool, "project-a", &owner, 1)
        .await
        .unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|share| share.root_key.as_str())
            .collect::<Vec<_>>(),
        ["page-sub"]
    );
    insert_space(
        &pool,
        SpaceRow {
            tag: 3,
            parent: PERSONAL,
            kind: "chat_channel",
            root: "channel-a",
            anchored: true,
            state: "active",
        },
    )
    .await;
    assert!(matches!(
        earlier_shares_up_to(&pool, "project-a", &owner, 1).await,
        Err(SpaceReadError::TooMany { limit: 1 })
    ));
    assert_eq!(
        earlier_shares_up_to(&pool, "project-a", &owner, 2)
            .await
            .unwrap()
            .len(),
        2
    );
}
