//! The share and issue commands' cores against a real sync pass of a coordinator that syncs
//! through a server alone:
//! sharing a project founds its space, issuing places the admission and saves the invitation,
//! and the scope access lists the invitee once the anchor sequences the admission.
//!
//! Accepting and joining need a second person's runtime reaching this anchor over the LAN,
//! which the app crate's tests do not compose; the replica's two-person tests cover them.

use super::CollaborationError;
use super::mailbox::{self, PersonMailbox};
use super::scoped::{
    InvitationOffer, InvitingDevice, ScopeTarget, access_view, deliver_invitation,
    issue_invitation, people_sources, plan_remove, require_capability, set_restricted, share,
    share_keeping_separate, share_summary, stop_sharing_space, transfer_ownership,
};
use crate::contacts::collaboration as records_store;
use crate::sync::host::{HeadlessHost, SyncHost};
use crate::vault::handoff::transport::tests::TestDirectory;
use crate::vault::process_managers::ProcessManagers;
use ganbaru_collaboration::{ChildSpaces, IssuedState, ShareableScopes};
use ganbaru_contacts::{PersonKeyPair, PersonPublicKey, RelayAddress};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{Capabilities, EncryptionKeyPair, ScopeKind, SpaceId};
use ganbaru_sync_replica::service::test_support::run_pass;
use ganbaru_sync_replica::service::{SpaceProposal, SyncRuntime};
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub(super) const VAULT_ID: &str = "vault-flow";
const DEVICE_ID: &str = "device-flow-desktop";
const TIMESTAMP: &str = "2027-01-01T00:00:00.000Z";
/// A local Chat agent no member of a shared space can resolve.
const LOCAL_AGENT: &str = "agent:0123456789abcdef0123456789abcdef";
/// A local Chat agent of the sharer on the project's roster, which the share publishes.
const ROSTER_AGENT: &str = "agent:fedcba9876543210fedcba9876543210";
/// Most passes a command waits through before the test fails.
pub(super) const MAX_PASSES: usize = 20;

/// An unlinked coordinator vault in `config_dir` holding the person identity and one project.
pub(super) async fn coordinator(config_dir: &Path, person_pkcs8: &[u8], person: &PersonKeyPair) {
    let database = crate::vault::activate_test_vault(
        config_dir,
        &config_dir.join("vault"),
        VAULT_ID,
        DEVICE_ID,
    )
    .expect("activate the vault");
    ganbaru_db::test_support::write_migrated_database(&database)
        .await
        .expect("write the vault database");
    let registry = DatabasePoolRegistry::default();
    let pool = registry
        .connect_path(&database)
        .await
        .expect("migrate the vault");
    let folder = database.parent().expect("vault folder");
    ganbaru_projects::conversion::convert(&pool, folder)
        .await
        .expect("convert projects");
    ganbaru_calendar::conversion::convert(&pool)
        .await
        .expect("convert calendar");
    ganbaru_notes::sync_keys::convert(&pool)
        .await
        .expect("convert notes");
    ganbaru_chat::conversion::convert(&pool)
        .await
        .expect("convert chat");
    ganbaru_chat::attachment_files::convert(&pool, folder)
        .await
        .expect("convert chat attachments");
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, '2026-01-01T00:00:00Z')",
    )
    .bind(person.public_key().to_text())
    .execute(&pool)
    .await
    .expect("insert the person identity");
    add_project(&pool, "shared").await;
    drop(pool);
    registry.close_all().await.expect("close vault pools");
    crate::contacts::identity::write_key_file(
        crate::sync::key_protection::test_wrapper().as_ref(),
        &crate::contacts::identity::person_key_path_in(config_dir, VAULT_ID),
        VAULT_ID,
        person_pkcs8,
    )
    .expect("store the person key");
}

/// A project with one section and one status, as a share's baseline restates it.
pub(super) async fn add_project(pool: &SqlitePool, id: &str) {
    sqlx::query(
        "INSERT INTO projects (id, name, created_at, updated_at) VALUES (?1, ?1, ?2, ?2);
         INSERT INTO collab_placements (id, order_key, created_at, updated_at)
         VALUES (?1, 'a0', ?2, ?2);
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES (?1 || '-section', ?1, 'Section', ?2, ?2, 'a0');
         INSERT INTO project_statuses
            (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES (?1 || '-status', ?1, 'Open', 'not_started', 0, ?2, ?2, 'a0')",
    )
    .bind(id)
    .bind(TIMESTAMP)
    .execute(pool)
    .await
    .expect("insert the project");
}

/// Runs `command` while the sync pass of `host` keeps answering the runtime's requests. Both
/// futures are boxed so their joined state stays off the test thread's stack.
pub(super) async fn with_passes<T>(
    host: &HeadlessHost,
    runtime: &SyncRuntime,
    command: impl std::future::Future<Output = T>,
) -> T {
    let done = AtomicBool::new(false);
    let (outcome, ()) = tokio::join!(
        async {
            let outcome = Box::pin(command).await;
            done.store(true, Ordering::SeqCst);
            outcome
        },
        async {
            for _ in 0..MAX_PASSES {
                if done.load(Ordering::SeqCst) {
                    return;
                }
                spawned_pass(host, runtime).await.expect("sync pass");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("the command was not answered within {MAX_PASSES} passes");
        },
    );
    outcome
}

/// Runs one sync pass as a task of its own, as the desktop sync service runs it beside the
/// commands that wait on it, so the stack a test measures is the pass's own and not the pass
/// stacked under the test body.
pub(super) async fn spawned_pass(
    host: &HeadlessHost,
    runtime: &SyncRuntime,
) -> Result<ganbaru_sync_replica::service::status::SyncStatusView, String> {
    let (host, runtime) = (host.clone(), runtime.clone());
    tokio::spawn(async move { run_pass(&host, &runtime).await })
        .await
        .map_err(|error| format!("the sync pass task failed: {error}"))?
}

/// The scope access `person` sees, as the access command serializes it.
async fn access(
    pool: &SqlitePool,
    target: &ScopeTarget,
    person: &PersonKeyPair,
) -> serde_json::Value {
    let now = chrono::Utc::now().timestamp_millis();
    let own = person.public_key();
    let found = ganbaru_collaboration::space_of_scope(pool, target.kind, &target.root_key)
        .await
        .expect("read the scope's space")
        .map(|found| found.space);
    let people = people_sources(pool, Some((own, "Alice".to_string())), found, now)
        .await
        .expect("read people sources");
    let view = access_view(
        pool,
        target,
        &own,
        &people,
        &ShareableScopes::for_tests(&[target.kind]),
        ChildSpaces::released(),
        now,
    )
    .await
    .expect("read the scope access");
    serde_json::to_value(view).expect("serialize the scope access")
}

#[tokio::test]
async fn a_shared_project_issues_an_invitation_whose_invitee_the_scope_lists() {
    let (person_pkcs8, alice) = PersonKeyPair::generate().expect("person key");
    let bob = PersonKeyPair::generate()
        .expect("invitee key")
        .1
        .public_key();
    let directory = TestDirectory::new("collaboration-flow");
    let config_dir = directory.path().to_path_buf();
    coordinator(&config_dir, &person_pkcs8, &alice).await;
    let host =
        HeadlessHost::open_with(&config_dir, &ProcessManagers::default()).expect("open the host");
    // A desktop that added a server alone seals without a LAN link.
    host.sync_files(VAULT_ID)
        .expect("sync files")
        .mark_server_sync()
        .expect("mark server sync");
    let runtime = SyncRuntime::default();
    spawned_pass(&host, &runtime).await.expect("founding pass");
    let mut changes = runtime.collaboration_changes();
    changes.mark_unchanged();
    let pool = host.connect_for_sync().await.expect("vault pool");
    let target = ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "shared".to_string(),
    };
    let scopes = ShareableScopes::for_tests(&[ScopeKind::Project]);

    with_passes(
        &host,
        &runtime,
        share(
            &pool,
            &runtime,
            &target,
            &alice.public_key(),
            &scopes,
            ChildSpaces::released(),
        ),
    )
    .await
    .expect("share the project");
    // The share ends once the root is bound, so the invitation that follows finds it shared,
    // and the pass that bound it tells the collaboration lists.
    let shared = access(&pool, &target, &alice).await;
    assert!(
        changes.has_changed().expect("change signal"),
        "binding the root is a collaboration change"
    );
    assert_eq!(shared["sharing"], "shared", "{shared}");
    assert_eq!(shared["isOwner"], true, "{shared}");
    let again = share(
        &pool,
        &runtime,
        &target,
        &alice.public_key(),
        &scopes,
        ChildSpaces::released(),
    )
    .await;
    assert!(matches!(again, Err(CollaborationError::Refused(_))));

    let mailbox = PersonMailbox {
        relay: RelayAddress::parse("relay.example.org:7443").expect("relay address"),
        relay_pin: [9; 32],
        id: MailboxId::from_bytes([1; 16]),
        read_through: 0,
        seen: Vec::new(),
    };
    assert!(
        mailbox::insert(&pool, &mailbox)
            .await
            .expect("insert the mailbox")
    );
    let keys = host.key_store().expect("key store");
    let device = ganbaru_sync_replica::writer::ensure_device_key(keys.as_ref(), VAULT_ID)
        .expect("device key");
    let (device_id, tls) = host.pairing().identity().expect("pairing identity");
    let now = chrono::Utc::now().timestamp_millis();
    let certificate = super::commands::desktop_certificate(
        &alice,
        device_id,
        &device,
        tls.certificate.as_ref(),
        EncryptionKeyPair::generate()
            .expect("encryption key")
            .public_key(),
        now,
    )
    .expect("device certificate");
    let offer = InvitationOffer {
        target: target.clone(),
        invitee: bob,
        title: "Shared".to_string(),
        capabilities: Capabilities::COMMENT,
        access_end_ms: None,
    };
    let inviter = InvitingDevice {
        person: &alice,
        device: &device,
        certificate,
        endpoints: vec!["127.0.0.1:1".to_string()],
    };
    let invitation = with_passes(
        &host,
        &runtime,
        issue_invitation(&pool, &runtime, VAULT_ID, &offer, inviter, &scopes, now),
    )
    .await
    .expect("issue the invitation");
    assert_eq!(invitation.invitation.invitee, bob);
    let records = records_store::load(&pool).await.expect("load records");
    assert_eq!(
        records
            .ledger
            .get(&invitation.invitation.id)
            .map(|issued| issued.state),
        Some(IssuedState::Pending),
        "the issued invitation is saved"
    );
    assert!(
        !deliver_invitation(&pool, &alice, &invitation, now).await,
        "an invitee who is not a contact gets the invitation as a code"
    );

    // The anchor sequences the admission its outbox holds on a later pass.
    let listed = access_after_passes(&host, &runtime, &pool, &target, &alice, |view| {
        view["members"]
            .as_array()
            .is_some_and(|members| members.len() > 1)
    })
    .await;
    let invitee = listed["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|member| member["personKey"] == bob.to_text())
        .unwrap_or_else(|| panic!("the invitee is listed: {listed}"));
    // The admission grants access ahead of acceptance; the invitation stays pending until then.
    assert_eq!(invitee["status"], "active", "{listed}");
    assert_eq!(invitee["level"], "can_comment", "{listed}");
    assert_eq!(listed["invitations"][0]["state"], "pending", "{listed}");
}

/// The scope access after as many passes as it takes `ready` to hold, at most [`MAX_PASSES`].
async fn access_after_passes(
    host: &HeadlessHost,
    runtime: &SyncRuntime,
    pool: &SqlitePool,
    target: &ScopeTarget,
    person: &PersonKeyPair,
    ready: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let mut view = access(pool, target, person).await;
    for _ in 0..MAX_PASSES {
        if ready(&view) {
            return view;
        }
        spawned_pass(host, runtime).await.expect("sync pass");
        view = access(pool, target, person).await;
    }
    panic!("the scope access did not settle within {MAX_PASSES} passes: {view}");
}

#[tokio::test]
async fn folders_inside_a_shared_project_share_as_child_spaces_of_the_mode_asked() {
    let (person_pkcs8, alice) = PersonKeyPair::generate().expect("person key");
    let own = alice.public_key();
    let directory = TestDirectory::new("collaboration-child-flow");
    let config_dir = directory.path().to_path_buf();
    coordinator(&config_dir, &person_pkcs8, &alice).await;
    let host =
        HeadlessHost::open_with(&config_dir, &ProcessManagers::default()).expect("open the host");
    host.sync_files(VAULT_ID)
        .expect("sync files")
        .mark_server_sync()
        .expect("mark server sync");
    let runtime = SyncRuntime::default();
    let pool = host.connect_for_sync().await.expect("vault pool");
    for folder in ["folder-a", "folder-b"] {
        sqlx::query(
            "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
             VALUES (?1, 'shared', ?1, ?2, ?2)",
        )
        .bind(folder)
        .bind(TIMESTAMP)
        .execute(&pool)
        .await
        .expect("insert a notes folder");
    }
    for (page, folder) in [("page-a", "folder-a"), ("page-b", "folder-b")] {
        sqlx::query(
            "INSERT INTO notes_pages
                (id, parent_type, project_id, folder_id, title, created_time, last_edited_time)
             VALUES (?1, 'workspace', 'shared', ?2, ?1, ?3, ?3)",
        )
        .bind(page)
        .bind(folder)
        .bind(TIMESTAMP)
        .execute(&pool)
        .await
        .expect("insert a notes page");
    }
    // A database inside folder A and a relation from its page to a page in folder B, which
    // the summary counts as a link that leaves folder A.
    sqlx::query(
        "INSERT INTO notes_blocks (id, page_id, parent_type, parent_page_id, type, order_key)
         VALUES ('database-block', 'page-a', 'page_id', 'page-a', 'child_database', ?1)",
    )
    .bind(
        ganbaru_sync_contracts::OrderKey::rank(1)
            .expect("order key")
            .into_string(),
    )
    .execute(&pool)
    .await
    .expect("insert a database block");
    sqlx::query(
        "INSERT INTO notes_databases (id, block_id, parent_type, parent_page_id)
         VALUES ('database-a', 'database-block', 'page_id', 'page-a')",
    )
    .execute(&pool)
    .await
    .expect("insert a database");
    sqlx::query(
        "INSERT INTO notes_relation_edges (source_page_id, source_property_id, target_page_id, sync_key)
         VALUES ('page-a', 'relation', 'page-b', 'relation-edge')",
    )
    .execute(&pool)
    .await
    .expect("insert a relation edge");
    spawned_pass(&host, &runtime).await.expect("founding pass");
    let project = ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "shared".to_string(),
    };
    let folder = |key: &str| ScopeTarget {
        kind: ScopeKind::NotesFolder,
        root_key: key.to_string(),
    };
    let scopes = ShareableScopes::for_tests(&[ScopeKind::Project, ScopeKind::NotesFolder]);

    let before = share_summary(&pool, &folder("folder-a"), None)
        .await
        .expect("summarize the folder");
    let wire = serde_json::to_value(&before).expect("serialize the summary");
    assert_eq!(wire["pages"], 1, "{wire}");
    assert_eq!(wire["databases"], 1, "{wire}");
    assert_eq!(wire["outsideLinks"], 1, "{wire}");
    assert_eq!(wire["tasks"], 0, "{wire}");
    assert_eq!(wire["channels"], 0, "{wire}");
    assert_eq!(wire["files"], 0, "{wire}");
    assert_eq!(wire["assetBytes"], 0, "{wire}");
    assert_eq!(wire["capped"], false, "{wire}");
    let whole = serde_json::to_value(share_summary(&pool, &project, None).await.expect("summary"))
        .expect("serialize the summary");
    assert_eq!(whole["pages"], 2, "{whole}");
    assert_eq!(whole["outsideLinks"], 0, "{whole}");

    // Before the project is shared the folders live in the personal space, so restricting one
    // has no parent to follow.
    assert!(matches!(
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-b"),
            true,
            &own,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::NotChildSpace(_))
    ));
    with_passes(
        &host,
        &runtime,
        share(
            &pool,
            &runtime,
            &project,
            &own,
            &scopes,
            ChildSpaces::released(),
        ),
    )
    .await
    .expect("share the project");
    access_after_passes(&host, &runtime, &pool, &project, &alice, |view| {
        view["sharing"] == "shared"
    })
    .await;
    let project_view = access(&pool, &project, &alice).await;
    assert_eq!(project_view["isChild"], false, "{project_view}");
    assert_eq!(project_view["anchoredHere"], true, "{project_view}");

    // A closed switch founds no child space, whichever kinds are open: both founding paths
    // refuse before the pass is asked, so no space row appears and the folders stay private.
    let shared_spaces = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sync_spaces WHERE kind = 'shared'")
            .fetch_one(&pool)
            .await
            .expect("count the shared spaces")
    };
    let spaces_before = shared_spaces().await;
    assert!(matches!(
        share(
            &pool,
            &runtime,
            &folder("folder-a"),
            &own,
            &scopes,
            ChildSpaces::closed()
        )
        .await,
        Err(CollaborationError::ChildSpacesClosed(_))
    ));
    assert!(matches!(
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-b"),
            true,
            &own,
            &scopes,
            ChildSpaces::closed()
        )
        .await,
        Err(CollaborationError::ChildSpacesClosed(_))
    ));
    spawned_pass(&host, &runtime)
        .await
        .expect("pass after the refusals");
    assert_eq!(shared_spaces().await, spaces_before, "no child space row");
    let now = chrono::Utc::now().timestamp_millis();
    let people = people_sources(&pool, Some((own, "Alice".to_string())), None, now)
        .await
        .expect("read people sources");
    let closed = serde_json::to_value(
        access_view(
            &pool,
            &folder("folder-a"),
            &own,
            &people,
            &scopes,
            ChildSpaces::closed(),
            now,
        )
        .await
        .expect("read the folder's access"),
    )
    .expect("serialize the folder's access");
    assert_eq!(closed["sharing"], "private", "{closed}");
    assert_eq!(closed["childSpacesOpen"], false, "{closed}");
    assert_eq!(closed["shareBlock"], "child_spaces_closed", "{closed}");
    let block = |scopes: ShareableScopes, child_spaces: ChildSpaces| {
        let pool = pool.clone();
        let people = people.clone();
        async move {
            serde_json::to_value(
                access_view(
                    &pool,
                    &folder("folder-a"),
                    &own,
                    &people,
                    &scopes,
                    child_spaces,
                    now,
                )
                .await
                .expect("read the folder's access"),
            )
            .expect("serialize the folder's access")["shareBlock"]
                .clone()
        }
    };
    assert_eq!(
        block(ShareableScopes::released(), ChildSpaces::released()).await,
        "not_shareable",
        "a kind the build does not open is named before the parent"
    );
    let page = ScopeTarget {
        kind: ScopeKind::NotesPage,
        root_key: "page-b".to_string(),
    };
    let page_access = serde_json::to_value(
        access_view(
            &pool,
            &page,
            &own,
            &people,
            &ShareableScopes::released(),
            ChildSpaces::released(),
            now,
        )
        .await
        .expect("read the page's access"),
    )
    .expect("serialize the page's access");
    assert_eq!(
        page_access["shareBlock"],
        serde_json::Value::Null,
        "a release lets the owner on the anchoring device share a Notes page: {page_access}"
    );
    assert_eq!(
        block(scopes.clone(), ChildSpaces::released()).await,
        serde_json::Value::Null,
        "an open build lets the owner on the anchoring device share it"
    );

    // A person who does not own the parent, and a parent another device anchors, are named in
    // the view and refused by the share with the matching error, before the pass is asked.
    let stranger = PersonKeyPair::generate()
        .expect("stranger key")
        .1
        .public_key();
    let stranger_view = serde_json::to_value(
        access_view(
            &pool,
            &folder("folder-a"),
            &stranger,
            &people,
            &scopes,
            ChildSpaces::released(),
            now,
        )
        .await
        .expect("read the folder's access as a stranger"),
    )
    .expect("serialize the folder's access");
    assert_eq!(
        stranger_view["shareBlock"], "not_parent_owner",
        "{stranger_view}"
    );
    assert!(matches!(
        share(
            &pool,
            &runtime,
            &folder("folder-a"),
            &stranger,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::NotPermitted(_))
    ));
    let set_local_device = |device: String| {
        let pool = pool.clone();
        async move {
            sqlx::query("UPDATE sync_spaces SET local_device_id = ? WHERE kind = 'shared'")
                .bind(device)
                .execute(&pool)
                .await
                .expect("move the anchor");
        }
    };
    let local_device: String =
        sqlx::query_scalar("SELECT local_device_id FROM sync_spaces WHERE kind = 'shared' LIMIT 1")
            .fetch_one(&pool)
            .await
            .expect("read the local device");
    set_local_device("another.desktop".to_string()).await;
    assert_eq!(
        block(scopes.clone(), ChildSpaces::released()).await,
        "parent_anchored_elsewhere"
    );
    assert!(matches!(
        share(
            &pool,
            &runtime,
            &folder("folder-a"),
            &own,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::Refused(_))
    ));
    set_local_device(local_device).await;

    with_passes(
        &host,
        &runtime,
        share(
            &pool,
            &runtime,
            &folder("folder-a"),
            &own,
            &scopes,
            ChildSpaces::released(),
        ),
    )
    .await
    .expect("share the folder inside the project");
    let following = access_after_passes(
        &host,
        &runtime,
        &pool,
        &folder("folder-a"),
        &alice,
        |view| view["sharing"] == "shared",
    )
    .await;
    assert_eq!(following["isChild"], true, "{following}");
    assert_eq!(following["restricted"], false, "{following}");
    assert_eq!(following["anchoredHere"], true, "{following}");
    assert_eq!(following["childSpacesOpen"], true, "{following}");
    assert_eq!(following["isOwner"], true, "{following}");
    assert_eq!(
        serde_json::to_value(
            share_summary(&pool, &folder("folder-a"), None)
                .await
                .expect("summary")
        )
        .expect("serialize the summary"),
        wire,
        "the shared folder counts the rows its share moved"
    );

    with_passes(
        &host,
        &runtime,
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-b"),
            true,
            &own,
            &scopes,
            ChildSpaces::released(),
        ),
    )
    .await
    .expect("found the folder as a restricted space");
    let restricted = access_after_passes(
        &host,
        &runtime,
        &pool,
        &folder("folder-b"),
        &alice,
        |view| view["sharing"] == "shared",
    )
    .await;
    assert_eq!(restricted["isChild"], true, "{restricted}");
    assert_eq!(restricted["restricted"], true, "{restricted}");

    assert!(
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-b"),
            true,
            &own,
            &scopes,
            ChildSpaces::released()
        )
        .await
        .is_ok(),
        "a child already restricted stays as it is"
    );
    assert!(matches!(
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-a"),
            true,
            &own,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::MembershipFixed(_))
    ));
    assert!(matches!(
        set_restricted(
            &pool,
            &runtime,
            &project,
            true,
            &own,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::NotChildSpace(_))
    ));
    let stranger = PersonKeyPair::generate()
        .expect("stranger key")
        .1
        .public_key();
    assert!(matches!(
        set_restricted(
            &pool,
            &runtime,
            &folder("folder-a"),
            true,
            &stranger,
            &scopes,
            ChildSpaces::released()
        )
        .await,
        Err(CollaborationError::NotPermitted(_))
    ));
}

/// Admits `invitee` to `target` with the comment capability through the issue command; the
/// anchor sequences the admission on a later pass.
async fn invite(
    host: &HeadlessHost,
    runtime: &SyncRuntime,
    pool: &SqlitePool,
    alice: &PersonKeyPair,
    target: &ScopeTarget,
    invitee: PersonPublicKey,
    scopes: &ShareableScopes,
) {
    let keys = host.key_store().expect("key store");
    let device = ganbaru_sync_replica::writer::ensure_device_key(keys.as_ref(), VAULT_ID)
        .expect("device key");
    let (device_id, tls) = host.pairing().identity().expect("pairing identity");
    let now = chrono::Utc::now().timestamp_millis();
    let certificate = super::commands::desktop_certificate(
        alice,
        device_id,
        &device,
        tls.certificate.as_ref(),
        EncryptionKeyPair::generate()
            .expect("encryption key")
            .public_key(),
        now,
    )
    .expect("device certificate");
    let offer = InvitationOffer {
        target: target.clone(),
        invitee,
        title: target.root_key.clone(),
        capabilities: Capabilities::COMMENT,
        access_end_ms: None,
    };
    let inviter = InvitingDevice {
        person: alice,
        device: &device,
        certificate,
        endpoints: vec!["127.0.0.1:1".to_string()],
    };
    with_passes(
        host,
        runtime,
        issue_invitation(pool, runtime, VAULT_ID, &offer, inviter, scopes, now),
    )
    .await
    .expect("issue the invitation");
}

/// The direct and inherited capabilities of an active grant, `None` when the space records none.
type Grant = Option<(Option<i64>, Option<i64>)>;

/// The [`Grant`] `person` holds in the space of `target`.
async fn grant_of(pool: &SqlitePool, target: &ScopeTarget, person: &PersonPublicKey) -> Grant {
    let space = ganbaru_collaboration::space_of_scope(pool, target.kind, &target.root_key)
        .await
        .expect("read the scope's space")
        .expect("the scope is shared")
        .space;
    sqlx::query_as::<_, (Option<i64>, Option<i64>)>(
        "SELECT direct_capabilities, inherited_capabilities FROM sync_people
         WHERE space_id = ? AND person_key = ? AND removed_revision IS NULL
           AND (direct_capabilities IS NOT NULL OR inherited_capabilities IS NOT NULL)",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.as_bytes().as_slice())
    .fetch_optional(pool)
    .await
    .expect("read the grant")
}

/// The task history rows of the vault as event type and field name, in order.
async fn task_activity(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT event_type || ':' || coalesce(field_name, '') FROM project_task_change_events
         ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .expect("read the task history")
}

/// The key and actor of every task history row of the vault, by key.
async fn task_activity_actors(pool: &SqlitePool) -> Vec<(String, Option<String>)> {
    sqlx::query_as("SELECT id, actor_person_id FROM project_task_change_events ORDER BY id")
        .fetch_all(pool)
        .await
        .expect("read the task history actors")
}

/// Runs passes until `ready` holds for the grant of `person` in `target`, at most
/// [`MAX_PASSES`].
async fn grant_after_passes(
    host: &HeadlessHost,
    runtime: &SyncRuntime,
    pool: &SqlitePool,
    target: &ScopeTarget,
    person: &PersonPublicKey,
    ready: impl Fn(Grant) -> bool,
) -> Grant {
    let mut grant = grant_of(pool, target, person).await;
    for _ in 0..MAX_PASSES {
        if ready(grant) {
            return grant;
        }
        spawned_pass(host, runtime).await.expect("sync pass");
        grant = grant_of(pool, target, person).await;
    }
    panic!("the grant did not settle within {MAX_PASSES} passes: {grant:?}");
}

/// A project holding a folder shared with a guest and a folder kept to its own people is
/// shared: the project's new member reaches the first folder through the project and never the
/// second, the guest keeps the folder alone, and the joined folder lists inside the project.
/// Stopping the project share waits until the joined folder stops, a member the project removes
/// leaves the folder while its guest stays, and once the folder stops the project stops too. The
/// share forgets the task activity naming personal events and adopts history that names no
/// actor, and a build that does not share projects changes neither.
#[tokio::test]
async fn a_project_share_brings_in_earlier_shares_and_a_removal_takes_its_people_out() {
    let (person_pkcs8, alice) = PersonKeyPair::generate().expect("person key");
    let own = alice.public_key();
    let bob = PersonKeyPair::generate().expect("guest key").1.public_key();
    let carol = PersonKeyPair::generate()
        .expect("member key")
        .1
        .public_key();
    let directory = TestDirectory::new("collaboration-project-adoption-flow");
    let config_dir = directory.path().to_path_buf();
    coordinator(&config_dir, &person_pkcs8, &alice).await;
    let host =
        HeadlessHost::open_with(&config_dir, &ProcessManagers::default()).expect("open the host");
    host.sync_files(VAULT_ID)
        .expect("sync files")
        .mark_server_sync()
        .expect("mark server sync");
    let runtime = SyncRuntime::default();
    let pool = host.connect_for_sync().await.expect("vault pool");
    for folder in ["folder-guest", "folder-private"] {
        sqlx::query(
            "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
             VALUES (?1, 'shared', ?1, ?2, ?2)",
        )
        .bind(folder)
        .bind(TIMESTAMP)
        .execute(&pool)
        .await
        .expect("insert a notes folder");
    }
    sqlx::query(
        "INSERT INTO project_tasks
            (id, project_id, section_id, status_id, title, start_date, section_order_key,
             status_order_key, created_at, updated_at)
         VALUES ('task-planned', 'shared', 'shared-section', 'shared-status', 'Plan',
                 '2027-01-02', 'a0', 'a0', ?1, ?1);
         INSERT INTO project_task_change_events
            (id, task_id, event_type, field_name, old_value, new_value, occurred_at,
             actor_person_id)
         VALUES
            ('activity-scheduled', 'task-planned', 'scheduled', 'event_id', NULL,
             'personal-event', ?1, ?2),
            ('activity-unlinked', 'task-planned', 'event_unlinked', 'event_id',
             'personal-event', NULL, ?1, ?2),
            ('activity-date', 'task-planned', 'updated', 'start_date', NULL, '2027-01-02', ?1,
             NULL)",
    )
    .bind(TIMESTAMP)
    .bind(own.contact_id())
    .execute(&pool)
    .await
    .expect("insert a task with event activity");
    let mailbox = PersonMailbox {
        relay: RelayAddress::parse("relay.example.org:7443").expect("relay address"),
        relay_pin: [9; 32],
        id: MailboxId::from_bytes([1; 16]),
        read_through: 0,
        seen: Vec::new(),
    };
    assert!(
        mailbox::insert(&pool, &mailbox)
            .await
            .expect("insert the mailbox")
    );
    spawned_pass(&host, &runtime).await.expect("founding pass");
    let project = ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "shared".to_string(),
    };
    let refused = share_keeping_separate(
        &pool,
        &runtime,
        &project,
        &own,
        &ShareableScopes::for_tests(&[ScopeKind::NotesPage]),
        ChildSpaces::released(),
        &[],
    )
    .await;
    assert!(matches!(refused, Err(CollaborationError::NotShareable(_))));
    assert_eq!(
        task_activity(&pool).await,
        [
            "event_unlinked:event_id",
            "scheduled:event_id",
            "updated:start_date"
        ],
        "a build that does not share projects keeps the event activity"
    );
    assert!(
        task_activity_actors(&pool)
            .await
            .iter()
            .any(|(key, actor)| key == "activity-date" && actor.is_none()),
        "a refused share adopts nothing"
    );
    ganbaru_projects::task_people::add_task_person(
        &pool,
        ganbaru_projects::task_people::TaskPersonRole::Assignee,
        "task-planned".to_string(),
        LOCAL_AGENT.to_string(),
    )
    .await
    .expect("assign a local agent");
    sqlx::query(
        "INSERT INTO chat_participants
           (id, participant_kind, display_name, created_at, updated_at)
         VALUES (?1, 'ai_agent', 'Planner', ?2, ?2)",
    )
    .bind(ROSTER_AGENT)
    .bind(TIMESTAMP)
    .execute(&pool)
    .await
    .expect("insert the roster agent");
    sqlx::query(
        "INSERT INTO chat_agents (participant_id, provider_family_id, created_at, updated_at)
         VALUES (?1, 'claude', ?2, ?2)",
    )
    .bind(ROSTER_AGENT)
    .bind(TIMESTAMP)
    .execute(&pool)
    .await
    .expect("insert the roster agent's provider");
    ganbaru_projects::agents::add_project_agent(&pool, "shared", ROSTER_AGENT, None)
        .await
        .expect("add the agent to the roster");
    ganbaru_projects::task_people::add_task_person(
        &pool,
        ganbaru_projects::task_people::TaskPersonRole::Reviewer,
        "task-planned".to_string(),
        ROSTER_AGENT.to_string(),
    )
    .await
    .expect("assign the roster agent");
    let folder = |key: &str| ScopeTarget {
        kind: ScopeKind::NotesFolder,
        root_key: key.to_string(),
    };
    let guest_folder = folder("folder-guest");
    let private_folder = folder("folder-private");
    let scopes = ShareableScopes::for_tests(&[ScopeKind::Project, ScopeKind::NotesFolder]);

    for target in [&guest_folder, &private_folder] {
        let earlier = with_passes(
            &host,
            &runtime,
            share(
                &pool,
                &runtime,
                target,
                &own,
                &scopes,
                ChildSpaces::released(),
            ),
        )
        .await
        .expect("share a folder before the project");
        assert!(earlier.is_empty());
        access_after_passes(&host, &runtime, &pool, target, &alice, |view| {
            view["sharing"] == "shared"
        })
        .await;
    }
    invite(&host, &runtime, &pool, &alice, &guest_folder, bob, &scopes).await;
    grant_after_passes(&host, &runtime, &pool, &guest_folder, &bob, |grant| {
        grant.is_some()
    })
    .await;

    let summary = serde_json::to_value(
        share_summary(&pool, &project, Some(&own))
            .await
            .expect("summarize the project"),
    )
    .expect("serialize the summary");
    assert_eq!(
        summary["earlierShares"],
        serde_json::json!([
            { "kind": "notes_folder", "rootKey": "folder-guest", "title": "folder-guest", "others": 1, "effect": "joins" },
            { "kind": "notes_folder", "rootKey": "folder-private", "title": "folder-private", "others": 0, "effect": "joins" },
        ]),
        "{summary}"
    );

    let outcome = with_passes(
        &host,
        &runtime,
        share_keeping_separate(
            &pool,
            &runtime,
            &project,
            &own,
            &scopes,
            ChildSpaces::released(),
            &[(ScopeKind::NotesFolder, "folder-private".to_string())],
        ),
    )
    .await
    .expect("share the project");
    let outcome = serde_json::to_value(&outcome).expect("serialize the outcome");
    let effects = &outcome["earlierShares"];
    assert_eq!(
        effects[0]["effect"], "joined",
        "the anchor sequenced the link before the command answered: {effects}"
    );
    assert_eq!(effects[1]["effect"], "kept_separate", "{effects}");
    assert_eq!(
        outcome["removedAgents"], 1,
        "the share takes off the local agent no member can resolve: {outcome}"
    );
    let published =
        ganbaru_sync_contracts::chat_agents::published_agent_key(&own.contact_id(), ROSTER_AGENT)
            .expect("derive the published agent id");
    let assigned: Vec<(String, String)> =
        sqlx::query_as("SELECT role, participant_id FROM project_task_people")
            .fetch_all(&pool)
            .await
            .expect("read the task people");
    assert_eq!(
        assigned,
        [("reviewer".to_string(), published.clone())],
        "the share keeps the roster agent under its published id"
    );
    let roster: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT agent_id, added_by_person_id FROM project_agents")
            .fetch_all(&pool)
            .await
            .expect("read the roster");
    assert_eq!(roster, [(published.clone(), Some(own.contact_id()))]);
    let directory: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT agent_id, name, provider_label FROM collab_space_agents WHERE person_id = ?",
    )
    .bind(own.contact_id())
    .fetch_all(&pool)
    .await
    .expect("read the published agents");
    assert_eq!(
        directory,
        [(
            published.clone(),
            "Planner".to_string(),
            "Claude Code".to_string()
        )],
        "the founding publishes the roster agent with no grants"
    );
    assert_eq!(
        task_activity(&pool).await,
        [
            "updated:assignees",
            "updated:assignees",
            "updated:reviewers",
            "updated:start_date"
        ],
        "the share forgets the personal event activity, keeps the task's dates, records the \
         agent it took off, and records nothing for the agent it published"
    );
    let history = task_activity_actors(&pool).await;
    assert_eq!(history.len(), 4);
    for (key, actor) in &history {
        assert_eq!(actor.as_deref(), Some(own.contact_id().as_str()));
        assert!(
            ganbaru_sync_contracts::key_commits_to(key, &own.contact_id()),
            "the share records the sharer as the actor of history with none, under the \
             sharer's key: {key}"
        );
    }
    let shared_view = access_after_passes(&host, &runtime, &pool, &project, &alice, |view| {
        view["sharing"] == "shared"
    })
    .await;
    let homed: Vec<String> = sqlx::query_scalar(
        "SELECT row.row_key FROM sync_rows row
         JOIN sync_scopes scope ON scope.space_id = row.space_id
         WHERE scope.scope_kind = 'project' AND scope.root_key = 'shared'
           AND row.state = 'live'
           AND row.row_key IN (SELECT sync_key FROM collab_space_agents
                               UNION SELECT sync_key FROM project_task_people)",
    )
    .fetch_all(&pool)
    .await
    .expect("read the space's rows");
    assert_eq!(
        homed.len(),
        2,
        "the space holds the published agent and the task person naming it: {homed:?}"
    );
    let refused: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_refused_rows")
        .fetch_one(&pool)
        .await
        .expect("count the refused rows");
    assert_eq!(refused, 0);
    let live: Vec<_> = shared_view["earlierShares"]
        .as_array()
        .expect("earlier shares")
        .iter()
        .map(|share| (share["rootKey"].clone(), share["effect"].clone()))
        .collect();
    assert_eq!(
        live,
        [
            (
                serde_json::json!("folder-guest"),
                serde_json::json!("joined")
            ),
            (
                serde_json::json!("folder-private"),
                serde_json::json!("not_joined")
            ),
        ],
        "the shared project shows which earlier shares follow it: {shared_view}"
    );
    invite(&host, &runtime, &pool, &alice, &project, carol, &scopes).await;
    grant_after_passes(&host, &runtime, &pool, &project, &carol, |grant| {
        grant.is_some()
    })
    .await;

    let reached = grant_after_passes(&host, &runtime, &pool, &guest_folder, &carol, |grant| {
        grant.is_some_and(|(_, inherited)| inherited.is_some())
    })
    .await;
    assert_eq!(
        reached.map(|(direct, _)| direct),
        Some(None),
        "the project's member reaches the folder through the project alone"
    );
    assert_eq!(grant_of(&pool, &private_folder, &carol).await, None);
    assert_eq!(grant_of(&pool, &project, &bob).await, None);
    let guest = grant_of(&pool, &guest_folder, &bob).await;
    assert!(
        guest.is_some_and(|(direct, _)| direct.is_some()),
        "{guest:?}"
    );
    assert!(matches!(
        transfer_ownership(
            &pool,
            &project,
            &own,
            &carol,
            chrono::Utc::now().timestamp_millis()
        )
        .await,
        Err(CollaborationError::HasChildSpaces(_))
    ));

    let now = || chrono::Utc::now().timestamp_millis();
    assert!(
        matches!(
            stop_sharing_space(&pool, &project, &own, now()).await,
            Err(CollaborationError::HasChildSpaces(_))
        ),
        "a joined share keeps the project shared, as a folder founded inside it does"
    );
    let folder_view = access(&pool, &guest_folder, &alice).await;
    assert_eq!(folder_view["sharing"], "shared", "{folder_view}");
    assert_eq!(folder_view["isChild"], true, "{folder_view}");
    assert_eq!(folder_view["restricted"], false, "{folder_view}");
    let private_view = access(&pool, &private_folder, &alice).await;
    assert_eq!(private_view["isChild"], false, "{private_view}");

    let caller = require_capability(&pool, &project, &own, Capabilities::NONE, now())
        .await
        .expect("read the caller");
    let removal = plan_remove(&caller, &carol).expect("plan the removal");
    runtime
        .request_space_proposal(caller.space, SpaceProposal::Sign(removal))
        .expect("ask the pass to remove the member");
    grant_after_passes(&host, &runtime, &pool, &guest_folder, &carol, |grant| {
        grant.is_none()
    })
    .await;
    assert_eq!(
        grant_of(&pool, &guest_folder, &bob).await,
        guest,
        "the guest the folder admitted itself keeps their access"
    );

    let folder_space = stop_sharing_space(&pool, &guest_folder, &own, now())
        .await
        .expect("stop sharing the joined folder");
    runtime
        .request_stop_sharing(folder_space)
        .expect("ask the pass to stop sharing the folder");
    let mut stopping = stop_sharing_space(&pool, &project, &own, now()).await;
    for _ in 0..MAX_PASSES {
        if !matches!(stopping, Err(CollaborationError::HasChildSpaces(_))) {
            break;
        }
        spawned_pass(&host, &runtime).await.expect("sync pass");
        stopping = stop_sharing_space(&pool, &project, &own, now()).await;
    }
    let space = stopping.expect("stop sharing the project once its joined share stopped");
    runtime
        .request_stop_sharing(space)
        .expect("ask the pass to stop sharing");
    let closed = |space: SpaceId| {
        runtime
            .space_statuses()
            .iter()
            .any(|status| status.space == space && status.closed)
    };
    for _ in 0..MAX_PASSES {
        if closed(space) {
            break;
        }
        spawned_pass(&host, &runtime).await.expect("sync pass");
    }
    assert!(closed(space), "the project share closes");
    assert!(closed(folder_space), "the joined folder stays closed");
}
