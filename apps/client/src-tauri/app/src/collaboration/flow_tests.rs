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
    issue_invitation, people_sources, share,
};
use crate::contacts::collaboration as records_store;
use crate::sync::host::{HeadlessHost, SyncHost};
use crate::vault::handoff::transport::tests::TestDirectory;
use crate::vault::process_managers::ProcessManagers;
use ganbaru_collaboration::{IssuedState, ShareableScopes};
use ganbaru_contacts::{PersonKeyPair, RelayAddress};
use ganbaru_db::DatabasePoolRegistry;
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{Capabilities, EncryptionKeyPair, ScopeKind};
use ganbaru_sync_replica::service::SyncRuntime;
use ganbaru_sync_replica::service::test_support::run_pass;
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const VAULT_ID: &str = "vault-flow";
const DEVICE_ID: &str = "device-flow-desktop";
const TIMESTAMP: &str = "2027-01-01T00:00:00.000Z";
/// Most passes a command waits through before the test fails.
const MAX_PASSES: usize = 20;

/// An unlinked coordinator vault in `config_dir` holding the person identity and one project.
async fn coordinator(config_dir: &Path, person_pkcs8: &[u8], person: &PersonKeyPair) {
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
async fn add_project(pool: &SqlitePool, id: &str) {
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
async fn with_passes<T>(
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
                Box::pin(run_pass(host, runtime)).await.expect("sync pass");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("the command was not answered within {MAX_PASSES} passes");
        },
    );
    outcome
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
    let view = access_view(pool, target, &own, &people, now)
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
    run_pass(&host, &runtime).await.expect("founding pass");
    let pool = host.connect_for_sync().await.expect("vault pool");
    let target = ScopeTarget {
        kind: ScopeKind::Project,
        root_key: "shared".to_string(),
    };
    let scopes = ShareableScopes::for_tests(&[ScopeKind::Project]);

    with_passes(&host, &runtime, share(&pool, &runtime, &target, &scopes))
        .await
        .expect("share the project");
    // The pass reserves the root with the charter and binds it once the founding applies.
    let shared = access_after_passes(&host, &runtime, &pool, &target, &alice, |view| {
        view["sharing"] == "shared"
    })
    .await;
    assert_eq!(shared["sharing"], "shared", "{shared}");
    assert_eq!(shared["isOwner"], true, "{shared}");
    let again = share(&pool, &runtime, &target, &scopes).await;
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
        Box::pin(run_pass(host, runtime)).await.expect("sync pass");
        view = access(pool, target, person).await;
    }
    panic!("the scope access did not settle within {MAX_PASSES} passes: {view}");
}
