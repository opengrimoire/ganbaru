//! Private channels and direct conversations against a real sync pass of a coordinator that
//! anchors the shared project, as the share flow tests compose it.

use super::*;
use crate::collaboration::flow_tests::{
    MAX_PASSES, VAULT_ID, add_project, coordinator, spawned_pass, with_passes,
};
use crate::collaboration::mailbox::{self, PersonMailbox};
use crate::collaboration::scoped::{
    InvitationOffer, InvitingDevice, ScopeTarget, issue_invitation, share,
};
use crate::sync::host::{HeadlessHost, SyncHost};
use crate::vault::handoff::transport::tests::TestDirectory;
use crate::vault::process_managers::ProcessManagers;
use ganbaru_contacts::{PersonKeyPair, RelayAddress};
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{Capabilities, EncryptionKeyPair};
use ganbaru_sync_replica::service::SyncRuntime;

/// The scopes the tests open: the project and both private conversation roots.
fn open_scopes() -> ShareableScopes {
    ShareableScopes::for_tests(&[
        ScopeKind::Project,
        ScopeKind::ChatChannel,
        ScopeKind::ChatConversation,
    ])
}

/// A coordinator that anchors the shared project `shared`, with its sync runtime and pool.
struct Anchor {
    host: HeadlessHost,
    runtime: SyncRuntime,
    pool: SqlitePool,
    alice: PersonKeyPair,
    signer: DeviceSigner,
    /// Declared last so the folder outlives the host and pool that use it.
    _directory: TestDirectory,
}

impl Anchor {
    /// A coordinator that syncs through a server alone and has not shared anything yet.
    async fn open(name: &str) -> Self {
        let (person_pkcs8, alice) = PersonKeyPair::generate().expect("person key");
        let directory = TestDirectory::new(name);
        let config_dir = directory.path().to_path_buf();
        coordinator(&config_dir, &person_pkcs8, &alice).await;
        let host = HeadlessHost::open_with(&config_dir, &ProcessManagers::default())
            .expect("open the host");
        host.sync_files(VAULT_ID)
            .expect("sync files")
            .mark_server_sync()
            .expect("mark server sync");
        let runtime = SyncRuntime::default();
        spawned_pass(&host, &runtime).await.expect("founding pass");
        let pool = host.connect_for_sync().await.expect("vault pool");
        let keys = host.key_store().expect("key store");
        let device = ganbaru_sync_replica::writer::ensure_device_key(keys.as_ref(), VAULT_ID)
            .expect("device key");
        Self {
            _directory: directory,
            host,
            runtime,
            pool,
            alice,
            signer: DeviceSigner {
                device,
                vault_id: VAULT_ID.to_string(),
            },
        }
    }

    /// The coordinator once it shares the project `shared` and the share binds.
    async fn sharing(name: &str) -> Self {
        let anchor = Self::open(name).await;
        let target = ScopeTarget {
            kind: ScopeKind::Project,
            root_key: "shared".to_string(),
        };
        with_passes(
            &anchor.host,
            &anchor.runtime,
            share(
                &anchor.pool,
                &anchor.runtime,
                &target,
                &anchor.alice.public_key(),
                &open_scopes(),
                ChildSpaces::released(),
            ),
        )
        .await
        .expect("share the project");
        anchor
            .settle(|| async {
                space_of_scope(&anchor.pool, ScopeKind::Project, "shared")
                    .await
                    .expect("read the project's space")
                    .is_some_and(|found| found.state == ScopeState::Active)
            })
            .await;
        anchor
    }

    /// Runs passes until `ready` holds, at most [`MAX_PASSES`].
    async fn settle<F, Fut>(&self, ready: F)
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        for _ in 0..MAX_PASSES {
            if ready().await {
                return;
            }
            spawned_pass(&self.host, &self.runtime)
                .await
                .expect("sync pass");
        }
        panic!("the vault did not settle within {MAX_PASSES} passes");
    }

    /// Issues Bob an invitation to the project, which admits him ahead of his acceptance.
    async fn invite(&self, bob: PersonPublicKey) {
        let mailbox = PersonMailbox {
            relay: RelayAddress::parse("relay.example.org:7443").expect("relay address"),
            relay_pin: [9; 32],
            id: MailboxId::from_bytes([1; 16]),
            read_through: 0,
            seen: Vec::new(),
        };
        mailbox::insert(&self.pool, &mailbox)
            .await
            .expect("insert the mailbox");
        let (device_id, tls) = self.host.pairing().identity().expect("pairing identity");
        let now = chrono::Utc::now().timestamp_millis();
        let certificate = crate::collaboration::commands::desktop_certificate(
            &self.alice,
            device_id,
            &self.signer.device,
            tls.certificate.as_ref(),
            EncryptionKeyPair::generate()
                .expect("encryption key")
                .public_key(),
            now,
        )
        .expect("device certificate");
        let offer = InvitationOffer {
            target: ScopeTarget {
                kind: ScopeKind::Project,
                root_key: "shared".to_string(),
            },
            invitee: bob,
            title: "Shared".to_string(),
            capabilities: Capabilities::COMMENT,
            access_end_ms: None,
        };
        let inviter = InvitingDevice {
            person: &self.alice,
            device: &self.signer.device,
            certificate,
            endpoints: vec!["127.0.0.1:1".to_string()],
        };
        with_passes(
            &self.host,
            &self.runtime,
            issue_invitation(
                &self.pool,
                &self.runtime,
                VAULT_ID,
                &offer,
                inviter,
                &open_scopes(),
                now,
            ),
        )
        .await
        .expect("issue the invitation");
        let space = project_space(&self.pool).await;
        self.settle(|| async {
            let members = members_of_space(&self.pool, &space, super::super::scoped::now_ms())
                .await
                .expect("read the project's members");
            is_active(&members, &bob)
        })
        .await;
    }

    /// The private conversations Alice lists in `shared`.
    async fn listed(&self) -> serde_json::Value {
        let view = private_conversations(
            &self.pool,
            "shared",
            &self.alice.public_key(),
            &open_scopes(),
            ChildSpaces::released(),
            super::super::scoped::now_ms(),
        )
        .await
        .expect("list the private conversations");
        serde_json::to_value(view).expect("serialize the list")
    }

    /// Creates a private channel named `name` that lists `picks`.
    async fn create(
        &self,
        project_id: &str,
        name: &str,
        picks: &[PersonPublicKey],
        scopes: &ShareableScopes,
    ) -> Result<PrivateChannelCreated, CollaborationError> {
        let request = PrivateChannelRequest {
            project_id: project_id.to_string(),
            name: name.to_string(),
            topic: String::new(),
            member_keys: picks.iter().map(PersonPublicKey::to_text).collect(),
        };
        with_passes(
            &self.host,
            &self.runtime,
            create_private_channel(
                &self.pool,
                &self.runtime,
                &self.signer,
                &request,
                picks,
                &self.alice.public_key(),
                scopes,
                ChildSpaces::released(),
            ),
        )
        .await
    }

    /// Opens the direct conversation with `other`.
    async fn open_direct(
        &self,
        other: &PersonPublicKey,
    ) -> Result<DirectConversationOpened, CollaborationError> {
        with_passes(
            &self.host,
            &self.runtime,
            open_direct_conversation(
                &self.pool,
                &self.runtime,
                &self.signer,
                "shared",
                &self.alice.public_key(),
                other,
                &open_scopes(),
                ChildSpaces::released(),
            ),
        )
        .await
    }
}

/// The space of the project `shared`.
async fn project_space(pool: &SqlitePool) -> SpaceId {
    space_of_scope(pool, ScopeKind::Project, "shared")
        .await
        .expect("read the project's space")
        .expect("the project is shared")
        .space
}

/// How many conversation rows the vault holds.
async fn conversation_count(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM chat_conversations")
        .fetch_one(pool)
        .await
        .expect("count the conversations")
}

#[tokio::test]
async fn a_private_channel_founds_its_own_child_and_admits_the_members_it_lists() {
    let anchor = Anchor::sharing("private-channel-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;

    let created = anchor
        .create("shared", "Design", &[bob], &open_scopes())
        .await
        .expect("create the private channel");
    assert!(created.not_added.is_empty(), "{:?}", created.not_added);
    let channel_id = created.channel.id.as_str().to_string();
    assert!(
        ganbaru_sync_contracts::key_commits_to(
            &channel_id,
            &anchor.alice.public_key().contact_id()
        ),
        "{channel_id}"
    );
    let child = space_of_scope(&anchor.pool, ScopeKind::ChatChannel, &channel_id)
        .await
        .expect("read the channel's space")
        .expect("the channel has a space");
    assert_ne!(child.space, project_space(&anchor.pool).await);

    anchor
        .settle(|| async {
            anchor.listed().await["conversations"][0]["people"]
                .as_array()
                .is_some_and(|people| people.len() == 1)
        })
        .await;
    let listed = anchor.listed().await;
    assert_eq!(listed["projectShared"], true, "{listed}");
    assert_eq!(listed["block"], serde_json::Value::Null, "{listed}");
    let channel = &listed["conversations"][0];
    assert_eq!(channel["kind"], "channel", "{listed}");
    assert_eq!(channel["name"], "design", "{listed}");
    assert_eq!(channel["state"], "active", "{listed}");
    assert_eq!(channel["people"][0], bob.to_text(), "{listed}");

    // Creating it again with the same name picks the founded channel up.
    let again = anchor
        .create("shared", "DESIGN", &[bob], &open_scopes())
        .await
        .expect("resume the private channel");
    assert_eq!(again.channel.id.as_str(), channel_id);
    assert!(again.not_added.is_empty());

    // The direct conversation with Bob is founded once and opened again after.
    let direct = anchor
        .open_direct(&bob)
        .await
        .expect("open the direct conversation");
    let reopened = anchor.open_direct(&bob).await.expect("reopen it");
    assert_eq!(reopened.conversation_id, direct.conversation_id);
    anchor
        .settle(|| async {
            anchor
                .open_direct(&bob)
                .await
                .is_ok_and(|opened| opened.admitted)
        })
        .await;
    let listed = anchor.listed().await;
    let conversations = listed["conversations"].as_array().expect("conversations");
    let direct_view = conversations
        .iter()
        .find(|view| view["kind"] == "direct")
        .unwrap_or_else(|| panic!("the direct conversation is listed: {listed}"));
    assert_eq!(
        direct_view["conversationId"], direct.conversation_id,
        "{listed}"
    );
    assert_eq!(
        direct_view["channelId"],
        serde_json::Value::Null,
        "{listed}"
    );
}

#[tokio::test]
async fn private_conversations_are_refused_before_any_row_is_written() {
    let anchor = Anchor::open("private-refusals-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    add_project(&anchor.pool, "solo").await;
    let before = conversation_count(&anchor.pool).await;

    let unshared = anchor.create("solo", "Design", &[], &open_scopes()).await;
    assert!(
        matches!(unshared, Err(CollaborationError::NotShared(_))),
        "{unshared:?}"
    );
    let listed = serde_json::to_value(
        private_conversations(
            &anchor.pool,
            "solo",
            &anchor.alice.public_key(),
            &open_scopes(),
            ChildSpaces::released(),
            super::super::scoped::now_ms(),
        )
        .await
        .expect("list an unshared project"),
    )
    .expect("serialize the list");
    assert_eq!(listed["projectShared"], false, "{listed}");
    assert_eq!(conversation_count(&anchor.pool).await, before);

    let anchor = Anchor::sharing("private-refusals-shared-flow").await;
    let before = conversation_count(&anchor.pool).await;
    let closed = anchor
        .create(
            "shared",
            "Design",
            &[],
            &ShareableScopes::for_tests(&[ScopeKind::Project]),
        )
        .await;
    assert!(
        matches!(closed, Err(CollaborationError::NotShareable(_))),
        "{closed:?}"
    );
    let stranger = anchor
        .create("shared", "Design", &[bob], &open_scopes())
        .await;
    assert!(
        matches!(stranger, Err(CollaborationError::InvalidRequest(_))),
        "{stranger:?}"
    );
    let not_member = anchor.open_direct(&bob).await;
    assert!(
        matches!(not_member, Err(CollaborationError::InvalidRequest(_))),
        "{not_member:?}"
    );
    let with_self = anchor.open_direct(&anchor.alice.public_key()).await;
    assert!(
        matches!(with_self, Err(CollaborationError::InvalidRequest(_))),
        "{with_self:?}"
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
}
