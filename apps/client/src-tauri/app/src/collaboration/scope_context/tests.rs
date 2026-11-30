//! Scope context publishing from the rows a manager holds, and member shells filled from it,
//! against a migrated vault database.

use super::*;
use crate::contacts::tests::migrated_memory_pool;
use ganbaru_collaboration::{CollaborationRecords, InvitationId, JoinRecord, LogAnchor};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_projects::shells::list_shells;

const NOW: i64 = 1_800_000_000_000;
const STAMP: &str = "2027-01-15T08:00:00Z";

fn person(seed: u8) -> PersonPublicKey {
    PersonKeyPair::from_seed(&[seed; 32]).unwrap().public_key()
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

/// A personal space 1 and a shared space `tag` under it, bound to the channel `channel`.
async fn shared_channel(pool: &SqlitePool, tag: u8, channel: &str) -> SpaceId {
    shared_root(pool, tag, "chat_channel", channel).await
}

/// A personal space 1 and a shared space `tag` under it, bound to the root `root` of `kind`.
async fn shared_root(pool: &SqlitePool, tag: u8, kind: &str, root: &str) -> SpaceId {
    for (id, kind, parent) in [
        (space(1), "personal", None),
        (space(tag), "shared", Some(space(1))),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces
                (space_id, vault_id, kind, parent_space_id, membership, created_at_ms,
                 anchor_device_id, local_device_id)
             VALUES (?, ?, ?, ?, 'explicit', 0, 'anchor.desktop', 'anchor.desktop')",
        )
        .bind(id.as_bytes().as_slice())
        .bind(format!("vault-{}", id.as_bytes()[0]))
        .bind(kind)
        .bind(parent.map(|parent: SpaceId| parent.as_bytes().to_vec()))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO sync_scopes (scope_kind, root_key, space_id, state, bound_revision)
         VALUES (?, ?, ?, 'active', 1)",
    )
    .bind(kind)
    .bind(root)
    .bind(space(tag).as_bytes().as_slice())
    .execute(pool)
    .await
    .unwrap();
    space(tag)
}

async fn insert_project(pool: &SqlitePool, id: &str, name: &str, icon: &str, color: i64) {
    sqlx::query(
        "INSERT INTO projects (id, name, icon, color, icon_byte_size) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(name)
    .bind(icon)
    .bind(color)
    .bind(
        icon.starts_with(PROJECT_ICON_REFERENCE_PREFIX)
            .then_some(64_i64),
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_channel(pool: &SqlitePool, project: &str, channel: &str) {
    let conversation = format!("conversation:{channel}");
    sqlx::query(
        "INSERT INTO chat_conversations
            (id, project_id, conversation_kind, last_activity_at, created_at, updated_at)
         VALUES (?1, ?2, 'channel', ?3, ?3, ?3)",
    )
    .bind(&conversation)
    .bind(project)
    .bind(STAMP)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO chat_channels
            (id, project_id, conversation_id, name, topic, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'design', '', ?4, ?4)",
    )
    .bind(channel)
    .bind(project)
    .bind(&conversation)
    .bind(STAMP)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_member(pool: &SqlitePool, id: SpaceId, key: &PersonPublicKey, bits: u32) {
    sqlx::query(
        "INSERT INTO sync_people
            (space_id, person_key, is_owner, direct_capabilities, admitted_revision)
         VALUES (?, ?, 0, ?, 1)",
    )
    .bind(id.as_bytes().as_slice())
    .bind(key.as_bytes().as_slice())
    .bind(i64::from(bits))
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_joined(pool: &SqlitePool, id: SpaceId) {
    let record = JoinRecord {
        invitation: InvitationId::generate().unwrap(),
        device: "guest.desktop".to_string(),
        space: id,
        charter: [0x42; 32],
        scope: Some(ScopeKind::ChatChannel),
        enroll_by_ms: NOW,
        status: JoinStatus::Joined {
            anchor: LogAnchor {
                device_id: "d-4e84x516pdbgm55ta12ddjtey1v8jvsg".to_string(),
                tls_fingerprint: [7; 32],
            },
        },
    };
    let mut records = CollaborationRecords::default();
    records.joins.insert(record.invitation, record);
    ganbaru_sync_replica::service::join::save_records(pool, &records)
        .await
        .unwrap();
}

fn project(title: &str, icon: Option<&str>, color: Option<u8>) -> ScopeContextAncestor {
    ScopeContextAncestor {
        kind: ScopeContextKind::Project,
        title: title.to_string(),
        icon: icon.map(str::to_string),
        color,
    }
}

async fn context(pool: &SqlitePool, id: &SpaceId) -> Vec<ScopeContextAncestor> {
    scope_context_of_space(pool, id).await.unwrap()
}

#[tokio::test]
async fn a_channel_shows_its_project_and_follows_a_rename() {
    let pool = migrated_memory_pool().await;
    insert_project(&pool, "project:a", "  Launch  ", "rocket", 4).await;
    insert_channel(&pool, "project:a", "channel:a").await;
    let shared = shared_channel(&pool, 2, "channel:a").await;

    assert!(publish_space_context(&pool, &shared).await.unwrap());
    assert_eq!(
        context(&pool, &shared).await,
        vec![project("Launch", Some("rocket"), Some(4))]
    );
    assert!(
        !publish_space_context(&pool, &shared).await.unwrap(),
        "an unchanged project writes nothing"
    );

    sqlx::query("UPDATE projects SET name = 'Launch 2' WHERE id = 'project:a'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(publish_space_context(&pool, &shared).await.unwrap());
    assert_eq!(
        context(&pool, &shared).await,
        vec![project("Launch 2", Some("rocket"), Some(4))]
    );
}

#[tokio::test]
async fn an_icon_past_its_bound_is_omitted_and_a_long_title_is_cut() {
    let pool = migrated_memory_pool().await;
    let long_icon = "i".repeat(MAX_SCOPE_CONTEXT_ICON_CHARS + 1);
    let long_name = "n".repeat(MAX_SCOPE_CONTEXT_TITLE_CHARS + 20);
    insert_project(&pool, "project:a", &long_name, &long_icon, 9).await;
    insert_channel(&pool, "project:a", "channel:a").await;
    let shared = shared_channel(&pool, 2, "channel:a").await;

    assert!(publish_space_context(&pool, &shared).await.unwrap());
    let shown = context(&pool, &shared).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].icon, None);
    assert_eq!(
        shown[0].title.chars().count(),
        MAX_SCOPE_CONTEXT_TITLE_CHARS
    );
    assert_eq!(shown[0].color, Some(9));
}

#[tokio::test]
async fn a_managed_icon_file_or_no_icon_is_omitted() {
    let pool = migrated_memory_pool().await;
    let file = format!(
        "{PROJECT_ICON_REFERENCE_PREFIX}project-icons/{}.png",
        "a".repeat(64)
    );
    for (tag, icon) in [(2, file.as_str()), (3, MISSING_ICON_FALLBACK)] {
        let project_id = format!("project:{tag}");
        let channel = format!("channel:{tag}");
        insert_project(&pool, &project_id, "Launch", icon, 4).await;
        insert_channel(&pool, &project_id, &channel).await;
        let shared = shared_channel(&pool, tag, &channel).await;
        assert!(publish_space_context(&pool, &shared).await.unwrap());
        assert_eq!(
            context(&pool, &shared).await,
            vec![project("Launch", None, Some(4))],
            "icon {icon}"
        );
    }
}

#[tokio::test]
async fn a_device_without_the_root_leaves_the_published_context_alone() {
    let pool = migrated_memory_pool().await;
    let shared = shared_channel(&pool, 2, "channel:elsewhere").await;
    let published = vec![project("Launch", None, Some(1))];
    write_scope_context(&pool, &shared, &published)
        .await
        .unwrap();

    assert!(!publish_space_context(&pool, &shared).await.unwrap());
    assert_eq!(context(&pool, &shared).await, published);
}

#[tokio::test]
async fn only_a_person_who_manages_the_space_refreshes_its_context() {
    let pool = migrated_memory_pool().await;
    insert_project(&pool, "project:a", "Launch", "rocket", 4).await;
    insert_channel(&pool, "project:a", "channel:a").await;
    let shared = shared_channel(&pool, 2, "channel:a").await;
    insert_member(&pool, shared, &person(2), Capabilities::COMMENT.bits()).await;
    let manage = Capabilities::COMMENT
        .union(Capabilities::MANAGE_SPACE)
        .bits();
    insert_member(&pool, shared, &person(3), manage).await;

    assert!(!refresh_scope_context(&pool, &person(2), NOW).await.unwrap());
    assert!(context(&pool, &shared).await.is_empty());
    assert!(refresh_scope_context(&pool, &person(3), NOW).await.unwrap());
    assert_eq!(context(&pool, &shared).await.len(), 1);
}

#[tokio::test]
async fn a_joined_channel_without_its_project_gets_a_shell_that_follows_the_context() {
    let pool = migrated_memory_pool().await;
    let joined = shared_channel(&pool, 2, "channel:guest").await;
    insert_joined(&pool, joined).await;
    // A founded space has no join record, and a joined channel whose project this device
    // holds sits in its own tree: neither gets a shell.
    insert_project(&pool, "project:own", "Own", "folder", 0).await;
    insert_channel(&pool, "project:own", "channel:own").await;
    let founded = shared_channel(&pool, 3, "channel:own").await;
    write_scope_context(&pool, &founded, &[project("Own", None, None)])
        .await
        .unwrap();
    let held = shared_channel(&pool, 4, "channel:held").await;
    insert_channel(&pool, "project:own", "channel:held").await;
    insert_joined(&pool, held).await;

    assert!(fill_member_shells(&pool).await.unwrap());
    let mut conn = pool.acquire().await.unwrap();
    let shells = list_shells(&mut conn).await.unwrap();
    assert_eq!(shells.len(), 1);
    assert_eq!(shells[0].root_id, "channel:guest");
    assert_eq!(shells[0].root_kind, ShellRootKind::ChatChannel);
    assert_eq!(shells[0].context, None);
    drop(conn);

    write_scope_context(
        &pool,
        &joined,
        &[project("Launch", Some("rocket"), Some(4))],
    )
    .await
    .unwrap();
    assert!(applied_scope_context(&[SCOPE_CONTEXT_TABLE.to_string()]));
    assert!(fill_member_shells(&pool).await.unwrap());
    assert!(
        !fill_member_shells(&pool).await.unwrap(),
        "an unchanged context leaves the shell"
    );
    let mut conn = pool.acquire().await.unwrap();
    let shell = shell_of(&mut conn, "channel:guest").await.unwrap().unwrap();
    assert_eq!(shell.context.unwrap().title, "Launch");
}

#[tokio::test]
async fn joined_notes_roots_get_a_shell_unless_their_project_is_held() {
    let pool = migrated_memory_pool().await;
    insert_project(&pool, "project:own", "Own", "folder", 0).await;
    sqlx::query("INSERT INTO notes_folders (id, project_id, name) VALUES ('folder:held', 'project:own', 'Held')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notes_pages (id, project_id, title) VALUES ('page:held', 'project:own', 'Held')")
        .execute(&pool)
        .await
        .unwrap();
    for (tag, kind, root) in [
        (2, "notes_folder", "folder:held"),
        (3, "notes_page", "page:held"),
        (4, "notes_folder", "folder:guest"),
        (5, "notes_page", "page:guest"),
    ] {
        let joined = shared_root(&pool, tag, kind, root).await;
        insert_joined(&pool, joined).await;
    }

    assert!(fill_member_shells(&pool).await.unwrap());
    let mut conn = pool.acquire().await.unwrap();
    let shells: Vec<(String, ShellRootKind)> = list_shells(&mut conn)
        .await
        .unwrap()
        .into_iter()
        .map(|shell| (shell.root_id, shell.root_kind))
        .collect();
    assert_eq!(
        shells,
        vec![
            ("folder:guest".to_string(), ShellRootKind::NotesFolder),
            ("page:guest".to_string(), ShellRootKind::NotesPage),
        ]
    );
}
