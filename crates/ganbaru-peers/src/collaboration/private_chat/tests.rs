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
use ganbaru_chat_services::private_standing::direct_partner_left;
use ganbaru_contacts::{PersonKeyPair, RelayAddress};
use ganbaru_sync_contracts::mailbox::MailboxId;
use ganbaru_sync_contracts::{Capabilities, EncryptionKeyPair};
use ganbaru_sync_replica::service::SyncRuntime;
use ganbaru_vault::process_managers::ProcessManagers;
use ganbaru_vault::test_support::TestDirectory;

mod convert;

/// Passes after which the anchor has refused, and the outbox dropped, an admission signed by
/// a device no log enrolls.
const REFUSAL_PASSES: usize = 3;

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
        let host = HeadlessHost::open_with(
            &config_dir,
            &ProcessManagers::for_tests(),
            crate::test_support::vault_pools(),
            &crate::test_support::SYNC_DOMAINS,
            crate::test_support::APP_VERSION,
        )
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
                foundings: Foundings::default(),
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

    /// Runs `count` sync passes.
    async fn passes(&self, count: usize) {
        for _ in 0..count {
            spawned_pass(&self.host, &self.runtime)
                .await
                .expect("sync pass");
        }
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
        let certificate = crate::collaboration::invitations::desktop_certificate(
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
            &Foundings::default(),
            &open_scopes(),
            ChildSpaces::released(),
            Some(StartRoute::Here),
            super::super::scoped::now_ms(),
        )
        .await
        .expect("list the private conversations");
        serde_json::to_value(view).expect("serialize the list")
    }

    /// Creates a private channel named `name` that lists `picks`, signing with `signer`.
    async fn create_as(
        &self,
        signer: &DeviceSigner,
        project_id: &str,
        name: &str,
        picks: &[PersonPublicKey],
        scopes: &ShareableScopes,
    ) -> Result<PrivateChannelCreated, CollaborationError> {
        let request = PrivateChannelRequest {
            project_id: project_id.to_string(),
            name: name.to_string(),
            topic: "Plans".to_string(),
            member_keys: picks.iter().map(PersonPublicKey::to_text).collect(),
        };
        with_passes(
            &self.host,
            &self.runtime,
            create_private_channel(
                &self.pool,
                &self.runtime,
                signer,
                &request,
                picks,
                &self.alice.public_key(),
                scopes,
                ChildSpaces::released(),
                None,
            ),
        )
        .await
    }

    /// Creates a private channel named `name` that lists `picks`.
    async fn create(
        &self,
        project_id: &str,
        name: &str,
        picks: &[PersonPublicKey],
        scopes: &ShareableScopes,
    ) -> Result<PrivateChannelCreated, CollaborationError> {
        self.create_as(&self.signer, project_id, name, picks, scopes)
            .await
    }

    /// Opens the direct conversation with `other`, signing with `signer`.
    async fn open_direct_as(
        &self,
        signer: &DeviceSigner,
        other: &PersonPublicKey,
    ) -> Result<PrivateSettled, CollaborationError> {
        with_passes(
            &self.host,
            &self.runtime,
            open_direct_conversation(
                &self.pool,
                &self.runtime,
                signer,
                "shared",
                &self.alice.public_key(),
                other,
                &open_scopes(),
                ChildSpaces::released(),
                None,
            ),
        )
        .await
    }

    /// Opens the direct conversation with `other`.
    async fn open_direct(
        &self,
        other: &PersonPublicKey,
    ) -> Result<PrivateSettled, CollaborationError> {
        self.open_direct_as(&self.signer, other).await
    }

    /// Finishes setting up `conversation_id`.
    async fn finish(&self, conversation_id: &str) -> Result<PrivateSettled, CollaborationError> {
        with_passes(
            &self.host,
            &self.runtime,
            finish_private_conversation(
                &self.pool,
                &self.runtime,
                &self.signer,
                &named(conversation_id),
                &self.alice.public_key(),
                &open_scopes(),
                ChildSpaces::released(),
            ),
        )
        .await
    }

    /// A signer whose device key no log enrolls, so the anchor refuses every admission it
    /// signs.
    fn stranger_signer(&self) -> DeviceSigner {
        DeviceSigner {
            device: ganbaru_sync_contracts::DeviceKeyPair::generate()
                .expect("device key")
                .1,
            vault_id: self.signer.vault_id.clone(),
            foundings: Foundings::default(),
        }
    }

    /// The listed conversation `conversation_id`.
    async fn listed_one(&self, conversation_id: &str) -> serde_json::Value {
        let listed = self.listed().await;
        listed["conversations"]
            .as_array()
            .expect("conversations")
            .iter()
            .find(|view| view["conversationId"] == conversation_id)
            .cloned()
            .unwrap_or_else(|| panic!("{conversation_id} is listed: {listed}"))
    }

    /// Whether the listed conversation `conversation_id` admits exactly `person`.
    async fn admits_only(&self, conversation_id: &str, person: &PersonPublicKey) -> bool {
        let view = self.listed_one(conversation_id).await;
        view["people"].as_array().is_some_and(|people| {
            matches!(people.as_slice(), [one]
                if one["personKey"] == person.to_text() && one["admitted"] == true)
        })
    }
}

/// A request naming `conversation_id` of the project `shared`.
fn named(conversation_id: &str) -> PrivateConversationRequest {
    PrivateConversationRequest {
        project_id: "shared".to_string(),
        conversation_id: conversation_id.to_string(),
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

/// How many people wait to be admitted to `conversation_id`.
async fn waiting_count(pool: &SqlitePool, conversation_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM collaboration_private_admissions WHERE conversation_id = ?",
    )
    .bind(conversation_id)
    .fetch_one(pool)
    .await
    .expect("count the waiting admissions")
}

/// Whether the root of `root` is held on this device.
async fn is_held(pool: &SqlitePool, root: &ScopeRoot) -> bool {
    let mut conn = pool.acquire().await.expect("connection");
    root_held(&mut conn, root).await.expect("read the hold")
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
    assert!(
        created.settled.not_added.is_empty(),
        "{:?}",
        created.settled.not_added
    );
    assert_eq!(created.settled.stopped, None);
    assert_eq!(created.channel.topic, "Plans");
    let channel_id = created.channel.id.as_str().to_string();
    let conversation_id = created.settled.conversation_id.clone();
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
        .settle(|| anchor.admits_only(&conversation_id, &bob))
        .await;
    let listed = anchor.listed().await;
    assert_eq!(listed["projectShared"], true, "{listed}");
    assert_eq!(listed["block"], serde_json::Value::Null, "{listed}");
    let channel = anchor.listed_one(&conversation_id).await;
    assert_eq!(channel["kind"], "channel", "{channel}");
    assert_eq!(channel["name"], "design", "{channel}");
    assert_eq!(channel["state"], "active", "{channel}");
    assert_eq!(channel["createdBySelf"], true, "{channel}");
    assert_eq!(waiting_count(&anchor.pool, &conversation_id).await, 0);

    // The name stays taken: a second create with it writes nothing, and a founded channel
    // with nobody waiting finishes as a no-op.
    let before = conversation_count(&anchor.pool).await;
    let again = anchor
        .create("shared", "DESIGN", &[bob], &open_scopes())
        .await;
    assert!(
        matches!(again, Err(CollaborationError::InvalidRequest(_))),
        "{again:?}"
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
    let finished = anchor
        .finish(&conversation_id)
        .await
        .expect("finish a founded channel");
    assert_eq!(finished.state, PrivateStateView::Active);
    assert!(finished.not_added.is_empty());
    assert_eq!(finished.stopped, None);
    let discarded = discard_private_conversation(
        &anchor.pool,
        &named(&conversation_id),
        &anchor.alice.public_key(),
        &Foundings::default(),
    )
    .await;
    assert!(
        matches!(discarded, Err(CollaborationError::Refused(_))),
        "{discarded:?}"
    );

    // The direct conversation with Bob has a random id and is found again by its people.
    let direct = anchor
        .open_direct(&bob)
        .await
        .expect("open the direct conversation");
    assert!(
        ganbaru_sync_contracts::key_commits_to(
            &direct.conversation_id,
            &anchor.alice.public_key().contact_id()
        ),
        "{}",
        direct.conversation_id
    );
    assert!(
        !direct.conversation_id.contains(&bob.contact_id()),
        "{}",
        direct.conversation_id
    );
    let reopened = anchor.open_direct(&bob).await.expect("reopen it");
    assert_eq!(reopened.conversation_id, direct.conversation_id);
    anchor
        .settle(|| anchor.admits_only(&direct.conversation_id, &bob))
        .await;
    let direct_view = anchor.listed_one(&direct.conversation_id).await;
    assert_eq!(direct_view["kind"], "direct", "{direct_view}");
    assert_eq!(
        direct_view["channelId"],
        serde_json::Value::Null,
        "{direct_view}"
    );
}

#[tokio::test]
async fn a_direct_conversation_turns_read_only_once_its_other_person_leaves_the_project() {
    let anchor = Anchor::sharing("private-left-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let direct = anchor
        .open_direct(&bob)
        .await
        .expect("open the direct conversation");
    anchor
        .settle(|| anchor.admits_only(&direct.conversation_id, &bob))
        .await;
    assert!(
        !direct_partner_left(&anchor.pool, &direct.conversation_id)
            .await
            .expect("read the standing")
    );
    assert_eq!(
        anchor.listed_one(&direct.conversation_id).await["partnerLeft"],
        false
    );

    // Removing Bob from the project removes him from the conversation's space too, and the
    // conversation still names him while it stays read only.
    let project = project_space(&anchor.pool).await;
    anchor
        .runtime
        .request_space_proposal(
            project,
            ganbaru_sync_replica::service::SpaceProposal::Sign(
                ganbaru_sync_contracts::Entry::PersonRemove(ganbaru_sync_contracts::PersonRemove {
                    person_key: bob,
                }),
            ),
        )
        .expect("propose removing Bob");
    let child = space_of_scope(
        &anchor.pool,
        ScopeKind::ChatConversation,
        &direct.conversation_id,
    )
    .await
    .expect("read the conversation's space")
    .expect("the conversation is founded")
    .space;
    anchor
        .settle(|| async {
            let members = members_of_space(&anchor.pool, &child, super::super::scoped::now_ms())
                .await
                .expect("read the conversation's members");
            !is_active(&members, &bob)
        })
        .await;
    assert!(
        direct_partner_left(&anchor.pool, &direct.conversation_id)
            .await
            .expect("read the standing")
    );
    let view = anchor.listed_one(&direct.conversation_id).await;
    assert_eq!(view["partnerLeft"], true, "{view}");
    assert_eq!(view["people"][0]["personKey"], bob.to_text(), "{view}");
    assert_eq!(view["people"].as_array().map(Vec::len), Some(1), "{view}");
}

#[tokio::test]
async fn a_refused_admission_waits_until_the_setup_is_finished() {
    let anchor = Anchor::sharing("private-retry-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let stranger = anchor.stranger_signer();

    // A direct conversation whose admission the anchor refuses keeps Bob waiting, and opening
    // it again retries the admission instead of returning early. The outbox takes the
    // stranger's admission, and the anchor drops it on a later pass.
    let direct = anchor
        .open_direct_as(&stranger, &bob)
        .await
        .expect("open the direct conversation");
    assert_eq!(direct.state, PrivateStateView::Active);
    anchor.passes(REFUSAL_PASSES).await;
    let view = anchor.listed_one(&direct.conversation_id).await;
    assert_eq!(view["people"][0]["personKey"], bob.to_text(), "{view}");
    assert_eq!(view["people"][0]["admitted"], false, "{view}");
    assert_eq!(
        waiting_count(&anchor.pool, &direct.conversation_id).await,
        1
    );
    let reopened = anchor.open_direct(&bob).await.expect("reopen it");
    assert_eq!(reopened.conversation_id, direct.conversation_id);
    anchor
        .settle(|| async {
            anchor.open_direct(&bob).await.expect("reopen it");
            anchor.admits_only(&direct.conversation_id, &bob).await
        })
        .await;
    assert_eq!(
        waiting_count(&anchor.pool, &direct.conversation_id).await,
        0
    );

    // A private channel's refused admission is finished by its id.
    let created = anchor
        .create_as(&stranger, "shared", "Ops", &[bob], &open_scopes())
        .await
        .expect("create the private channel");
    let conversation_id = created.settled.conversation_id.clone();
    anchor.passes(REFUSAL_PASSES).await;
    assert!(!anchor.admits_only(&conversation_id, &bob).await);
    assert_eq!(waiting_count(&anchor.pool, &conversation_id).await, 1);
    anchor
        .settle(|| async {
            anchor
                .finish(&conversation_id)
                .await
                .expect("finish the setup");
            anchor.admits_only(&conversation_id, &bob).await
        })
        .await;
}

#[tokio::test]
async fn a_held_conversation_is_finished_or_discarded_by_its_id() {
    let anchor = Anchor::sharing("private-held-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let own = anchor.alice.public_key();

    // Rows held as a founding that failed leaves them: listed as held with Bob waiting.
    let held_rows = || {
        let requested = ChatChannelId::new(ganbaru_chat::ids::new_id("channel").expect("id"))
            .expect("channel id");
        NewConversationRows::channel(&own.contact_id(), "shared", &requested).expect("rows")
    };
    let kept = held_rows();
    insert_held(
        &anchor.pool,
        &kept,
        Some(("kept", "Kept topic")),
        &[bob],
        super::super::scoped::now_ms(),
    )
    .await
    .expect("hold the rows");
    let view = anchor.listed_one(&kept.conversation_id).await;
    assert_eq!(view["state"], "held", "{view}");
    assert_eq!(view["createdBySelf"], true, "{view}");
    assert_eq!(view["people"][0]["admitted"], false, "{view}");

    anchor
        .settle(|| async {
            anchor
                .finish(&kept.conversation_id)
                .await
                .expect("finish the setup");
            anchor.admits_only(&kept.conversation_id, &bob).await
        })
        .await;
    let kept_channel = kept.channel_id().expect("channel id");
    let channel = read_channel(&anchor.pool, &kept_channel)
        .await
        .expect("read the channel");
    assert_eq!(channel.topic, "Kept topic");

    // Discarding held rows deletes them and their waiting people and releases the hold.
    let dropped = held_rows();
    insert_held(
        &anchor.pool,
        &dropped,
        Some(("dropped", "")),
        &[bob],
        super::super::scoped::now_ms(),
    )
    .await
    .expect("hold the rows");
    let root = scope_root(
        ScopeKind::ChatChannel,
        dropped.channel_id.as_deref().expect("channel id"),
    )
    .expect("root");
    let before = conversation_count(&anchor.pool).await;
    discard_private_conversation(
        &anchor.pool,
        &named(&dropped.conversation_id),
        &own,
        &Foundings::default(),
    )
    .await
    .expect("discard the held rows");
    assert_eq!(conversation_count(&anchor.pool).await, before - 1);
    assert_eq!(
        waiting_count(&anchor.pool, &dropped.conversation_id).await,
        0
    );
    assert!(!is_held(&anchor.pool, &root).await);

    // Someone else's conversation is neither finished nor discarded.
    let foreign = named(&kept.conversation_id);
    let not_creator =
        discard_private_conversation(&anchor.pool, &foreign, &bob, &Foundings::default()).await;
    assert!(
        matches!(not_creator, Err(CollaborationError::NotPermitted(_))),
        "{not_creator:?}"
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
            &Foundings::default(),
            &open_scopes(),
            ChildSpaces::released(),
            Some(StartRoute::Here),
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

#[tokio::test]
async fn a_direct_conversation_with_a_blocked_person_stays_listed_and_refuses_new_ones() {
    let anchor = Anchor::sharing("private-blocked-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let direct = anchor
        .open_direct(&bob)
        .await
        .expect("open the direct conversation");
    anchor
        .settle(|| anchor.admits_only(&direct.conversation_id, &bob))
        .await;

    let bob_key = bob.to_text();
    ganbaru_people::store::block_contact(
        &anchor.pool,
        ganbaru_people::store::NewContact {
            public_key: &bob_key,
            display_name: "Bob",
            color: 3,
            card: None,
        },
        chrono::Utc::now(),
    )
    .await
    .expect("block Bob");
    // It stays listed to read, counting nothing unread.
    let listed = anchor.listed().await;
    let kept = listed["conversations"]
        .as_array()
        .expect("conversations")
        .iter()
        .find(|view| view["conversationId"] == direct.conversation_id.as_str())
        .unwrap_or_else(|| panic!("the blocked conversation is listed: {listed}"));
    assert_eq!(kept["unreadCount"], 0, "{listed}");

    // Nothing new is started with a blocked person.
    let before = conversation_count(&anchor.pool).await;
    let reopened = anchor.open_direct(&bob).await;
    assert!(
        matches!(reopened, Err(CollaborationError::Refused(_))),
        "{reopened:?}"
    );
    let channel = anchor
        .create("shared", "Design", &[bob], &open_scopes())
        .await;
    assert!(
        matches!(channel, Err(CollaborationError::Refused(_))),
        "{channel:?}"
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);

    // Unblocking keeps the conversation it always was.
    let row = ganbaru_people::store::contact_by_key(&anchor.pool, &bob_key)
        .await
        .expect("read the block")
        .expect("Bob is blocked");
    let unblocked = ganbaru_people::store::remove_contact(
        &anchor.pool,
        &row.id,
        row.revision,
        ganbaru_people::store::ContactState::Blocked,
        chrono::Utc::now(),
    )
    .await
    .expect("unblock Bob");
    assert!(unblocked);
    assert!(anchor.admits_only(&direct.conversation_id, &bob).await);
}

impl Anchor {
    /// Runs the pass's retry of unfinished setups at `now`, signed by `signer`.
    async fn retry(
        &self,
        signer: &DeviceSigner,
        retries: &mut SetupRetries,
        now: std::time::Instant,
    ) -> bool {
        let own = self.alice.public_key();
        with_passes(
            &self.host,
            &self.runtime,
            retry_unfinished(&self.pool, &self.runtime, signer, &own, retries, now),
        )
        .await
        .expect("retry the unfinished setups")
    }

    /// Retries the unfinished setups at `now` and runs a sync pass until `conversation_id`
    /// admits only `person`.
    async fn retry_until_admitted(
        &self,
        retries: &mut SetupRetries,
        now: std::time::Instant,
        conversation_id: &str,
        person: &PersonPublicKey,
    ) {
        for _ in 0..MAX_PASSES {
            if self.admits_only(conversation_id, person).await {
                return;
            }
            self.retry(&self.signer, retries, now).await;
            spawned_pass(&self.host, &self.runtime)
                .await
                .expect("sync pass");
        }
        panic!("the setup did not settle within {MAX_PASSES} passes");
    }
}

#[tokio::test]
async fn an_unfinished_setup_is_retried_by_the_pass_with_a_growing_wait() {
    let anchor = Anchor::sharing("private-pass-retry-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let own = anchor.alice.public_key();

    // An admission the anchor refuses is tried once, then not again until its wait passes.
    let stranger = anchor.stranger_signer();
    let direct = anchor
        .open_direct_as(&stranger, &bob)
        .await
        .expect("open the direct conversation");
    anchor.passes(REFUSAL_PASSES).await;
    let start = std::time::Instant::now();
    let mut retries = SetupRetries::default();
    assert!(anchor.retry(&stranger, &mut retries, start).await);
    anchor.passes(REFUSAL_PASSES).await;
    assert!(
        !anchor.retry(&anchor.signer, &mut retries, start).await,
        "a refused admission waits before its next retry"
    );
    assert!(!anchor.admits_only(&direct.conversation_id, &bob).await);

    // Once the wait passes, a later retry admits Bob without Finish setting up.
    let later = start + std::time::Duration::from_secs(60);
    anchor
        .retry_until_admitted(&mut retries, later, &direct.conversation_id, &bob)
        .await;
    assert_eq!(
        waiting_count(&anchor.pool, &direct.conversation_id).await,
        0
    );

    // Rows held by a founding that failed are founded and their people admitted on their own.
    let requested =
        ChatChannelId::new(ganbaru_chat::ids::new_id("channel").expect("id")).expect("channel id");
    let held = NewConversationRows::channel(&own.contact_id(), "shared", &requested).expect("rows");
    insert_held(
        &anchor.pool,
        &held,
        Some(("held", "")),
        &[bob],
        super::super::scoped::now_ms(),
    )
    .await
    .expect("hold the rows");
    anchor
        .retry_until_admitted(
            &mut SetupRetries::default(),
            later,
            &held.conversation_id,
            &bob,
        )
        .await;
}

/// The device id a phone records its starts under.
const PHONE: &str = "phone-1";

impl Anchor {
    /// The personal log as this vault reads it.
    async fn authorization(&self) -> ganbaru_sync::AuthorizationView {
        crate::sync::personal_authorization(&self.pool, VAULT_ID)
            .await
            .expect("read the personal log")
            .expect("the vault has a personal log")
    }

    /// A phone of Alice's that records starts against this vault.
    fn phone<'a>(
        &'a self,
        authorization: &'a ganbaru_sync::AuthorizationView,
        scopes: &'a ShareableScopes,
        foundings: &'a Foundings,
        own: &'a PersonPublicKey,
    ) -> super::starts::Starter<'a> {
        super::starts::Starter {
            pool: &self.pool,
            own,
            device_id: PHONE,
            foundings,
            authorization: Some(authorization),
            scopes,
            child_spaces: ChildSpaces::released(),
            now_ms: super::super::scoped::now_ms(),
        }
    }

    /// This desktop's device id.
    fn device_id(&self) -> String {
        self.host.pairing().identity().expect("pairing identity").0
    }

    /// Acts on the starts due on this desktop now, as one that holds the person key or not.
    async fn act(&self, holds_person_key: bool) -> bool {
        self.act_at(holds_person_key, super::super::scoped::now_ms())
            .await
    }

    /// Acts on the starts due on this desktop at `now_ms`, as one that holds the person key or
    /// not, among the live desktops of the personal log.
    async fn act_at(&self, holds_person_key: bool, now_ms: i64) -> bool {
        let device_id = self.device_id();
        let authorization = self.authorization().await;
        let desktops = super::starts::live_desktops(Some(&authorization), &device_id);
        self.act_as(&device_id, holds_person_key, &desktops, now_ms)
            .await
    }

    /// Acts on the starts due at `now_ms` as the desktop `device_id` of this vault, among the
    /// live desktops `desktops`.
    async fn act_as(
        &self,
        device_id: &str,
        holds_person_key: bool,
        desktops: &[String],
        now_ms: i64,
    ) -> bool {
        let records = crate::contacts::collaboration::load(&self.pool)
            .await
            .expect("load the records");
        let own = self.alice.public_key();
        let scopes = open_scopes();
        let actor = super::starts::Actor {
            pool: &self.pool,
            runtime: &self.runtime,
            signer: &self.signer,
            own: &own,
            device_id,
            holds_person_key,
            live_desktops: desktops,
            scopes: &scopes,
            child_spaces: ChildSpaces::released(),
        };
        with_passes(
            &self.host,
            &self.runtime,
            super::starts::act_on_starts_with(&actor, &records, now_ms),
        )
        .await
        .expect("act on the starts")
    }

    /// Claims and founds the start `start_id` while the phone discards it between the founding
    /// and the record of its outcome. Returns whether the outcome moved the start.
    async fn found_while_discarded(&self, start_id: &str) -> bool {
        let device_id = self.device_id();
        let own = self.alice.public_key();
        let scopes = open_scopes();
        let actor = super::starts::Actor {
            pool: &self.pool,
            runtime: &self.runtime,
            signer: &self.signer,
            own: &own,
            device_id: &device_id,
            holds_person_key: true,
            live_desktops: std::slice::from_ref(&device_id),
            scopes: &scopes,
            child_spaces: ChildSpaces::released(),
        };
        let start = self.start(start_id).await;
        let reference = super::starts::PrivateStartRef {
            project_id: start.project_id.clone(),
            start_id: start_id.to_string(),
        };
        with_passes(&self.host, &self.runtime, async {
            let claimed = super::starts::claim_start(
                &self.pool,
                &start,
                &device_id,
                super::super::scoped::now_ms(),
            )
            .await
            .expect("claim the start")
            .expect("the claim wins");
            let outcome = super::starts::found_start(&actor, &claimed).await;
            super::starts::discard_start(&self.pool, &reference)
                .await
                .expect("discard the claimed start");
            super::starts::record_outcome(&actor, &claimed, outcome).await
        })
        .await
        .expect("record the outcome")
    }

    /// Records a waiting direct start with `other` that the phone made at `created_at_ms`,
    /// naming `actor` to act first.
    async fn start_naming(
        &self,
        actor: &str,
        other: &PersonPublicKey,
        created_at_ms: i64,
    ) -> ganbaru_collaboration::PrivateStart {
        let start = ganbaru_collaboration::PrivateStart::new(
            PHONE,
            actor,
            "shared",
            ganbaru_collaboration::PrivateStartRequest::Direct { person: *other },
            created_at_ms,
        )
        .expect("a start");
        super::starts::insert_start(&self.pool, &start)
            .await
            .expect("record the start");
        start
    }

    /// The start `start_id` as the vault holds it.
    async fn start(&self, start_id: &str) -> ganbaru_collaboration::PrivateStart {
        let id = ganbaru_collaboration::PrivateStartId::from_hex(start_id).expect("start id");
        crate::contacts::collaboration::load(&self.pool)
            .await
            .expect("load the records")
            .starts
            .get(&id)
            .cloned()
            .expect("the start is recorded")
    }
}

/// The id of the start `answer` reports.
fn starting_id(answer: &super::starts::StartAnswer) -> String {
    match answer {
        super::starts::StartAnswer::Starting { start_id } => start_id.clone(),
        other => panic!("expected a start: {other:?}"),
    }
}

#[tokio::test]
async fn a_phone_start_is_founded_by_the_desktop_and_admits_the_other_person() {
    let anchor = Anchor::sharing("private-start-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let authorization = anchor.authorization().await;
    let (scopes, foundings, own) = (
        open_scopes(),
        Foundings::default(),
        anchor.alice.public_key(),
    );
    let phone = anchor.phone(&authorization, &scopes, &foundings, &own);
    let before = conversation_count(&anchor.pool).await;

    let direct = super::starts::start_direct(&phone, "shared", &bob)
        .await
        .expect("start the direct conversation");
    let direct_id = starting_id(&direct);
    let again = super::starts::start_direct(&phone, "shared", &bob)
        .await
        .expect("start it again");
    assert_eq!(starting_id(&again), direct_id);
    let channel_request = PrivateChannelRequest {
        project_id: "shared".to_string(),
        name: "Design".to_string(),
        topic: "Plans".to_string(),
        member_keys: vec![bob.to_text()],
    };
    let channel_id = starting_id(
        &super::starts::start_channel(&phone, &channel_request)
            .await
            .expect("start the private channel"),
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
    let start = anchor.start(&direct_id).await;
    assert_eq!(start.requested_by, PHONE);
    assert_eq!(start.actor, anchor.device_id());
    let listed = anchor.listed().await;
    let starts = listed["starts"].as_array().expect("starts");
    assert_eq!(starts.len(), 2, "{listed}");
    // Both starts carry the same time, so their order follows their random ids.
    let listed_start = |id: &str| {
        starts
            .iter()
            .find(|start| start["startId"] == id)
            .unwrap_or_else(|| panic!("start {id} is listed: {listed}"))
    };
    assert_eq!(listed_start(&direct_id)["kind"], "direct", "{listed}");
    assert_eq!(
        listed_start(&direct_id)["failure"],
        serde_json::Value::Null,
        "{listed}"
    );
    assert_eq!(listed_start(&channel_id)["name"], "design", "{listed}");

    assert!(anchor.act(true).await);
    let ganbaru_collaboration::PrivateStartState::Founded { conversation_id } =
        anchor.start(&direct_id).await.state
    else {
        panic!("the direct start is founded");
    };
    let ganbaru_collaboration::PrivateStartState::Founded {
        conversation_id: channel_conversation,
    } = anchor.start(&channel_id).await.state
    else {
        panic!("the channel start is founded");
    };
    anchor
        .settle(|| anchor.admits_only(&conversation_id, &bob))
        .await;
    anchor
        .settle(|| anchor.admits_only(&channel_conversation, &bob))
        .await;
    let listed = anchor.listed().await;
    assert_eq!(listed["starts"], serde_json::json!([]), "{listed}");
    assert!(
        !anchor.act(true).await,
        "a founded start is not acted on again"
    );
    let opened = super::starts::start_direct(&phone, "shared", &bob)
        .await
        .expect("open the founded conversation");
    assert!(
        matches!(&opened, super::starts::StartAnswer::Opened { conversation_id: found }
            if *found == conversation_id),
        "{opened:?}"
    );
}

#[tokio::test]
async fn a_desktop_without_the_person_key_fails_the_start_and_the_phone_can_discard_it() {
    let anchor = Anchor::sharing("private-start-refused-flow").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let authorization = anchor.authorization().await;
    let (scopes, foundings, own) = (
        open_scopes(),
        Foundings::default(),
        anchor.alice.public_key(),
    );
    let phone = anchor.phone(&authorization, &scopes, &foundings, &own);
    let before = conversation_count(&anchor.pool).await;

    let start_id = starting_id(
        &super::starts::start_direct(&phone, "shared", &bob)
            .await
            .expect("start the direct conversation"),
    );
    assert!(anchor.act(false).await);
    assert_eq!(
        anchor.start(&start_id).await.state,
        ganbaru_collaboration::PrivateStartState::Failed(
            ganbaru_collaboration::StartFailure::KeyUnavailable
        )
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
    let listed = anchor.listed().await;
    assert_eq!(
        listed["starts"][0]["failure"], "key_unavailable",
        "{listed}"
    );

    // The only desktop failed for lack of the key, so nothing can act on a retry.
    let records = crate::contacts::collaboration::load(&anchor.pool)
        .await
        .expect("load the records");
    assert_eq!(
        super::starts::start_actor(Some(&authorization), &records),
        None
    );
    let reference = super::starts::PrivateStartRef {
        project_id: "shared".to_string(),
        start_id: start_id.clone(),
    };
    let retried = super::starts::retry_start(&phone, &reference).await;
    assert!(
        matches!(retried, Err(CollaborationError::DesktopOnly(_))),
        "{retried:?}"
    );

    super::starts::discard_start(&anchor.pool, &reference)
        .await
        .expect("discard the failed start");
    let listed = anchor.listed().await;
    assert_eq!(listed["starts"], serde_json::json!([]), "{listed}");
    let records = crate::contacts::collaboration::load(&anchor.pool)
        .await
        .expect("load the records");
    assert_eq!(
        super::starts::start_actor(Some(&authorization), &records),
        Some(anchor.device_id())
    );
    let discarded = super::starts::discard_start(&anchor.pool, &reference).await;
    assert!(
        matches!(discarded, Err(CollaborationError::Refused(_))),
        "{discarded:?}"
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
}

/// The conversation a founded start records.
fn founded_conversation(start: &ganbaru_collaboration::PrivateStart) -> String {
    match &start.state {
        ganbaru_collaboration::PrivateStartState::Founded { conversation_id } => {
            conversation_id.clone()
        }
        other => panic!("expected a founded start: {other:?}"),
    }
}

#[tokio::test]
async fn another_desktop_founds_a_start_once_its_named_desktop_stays_silent() {
    let anchor = Anchor::sharing("private-start-failover").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let created = super::super::scoped::now_ms();
    let start = anchor.start_naming("desktop-silent", &bob, created).await;
    let start_id = start.id.to_hex();

    let early = created + ganbaru_collaboration::START_FAILOVER_MS - 1;
    assert!(!anchor.act_at(true, early).await);
    assert_eq!(
        anchor.start(&start_id).await.state,
        ganbaru_collaboration::PrivateStartState::Waiting
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);

    let silent = created + ganbaru_collaboration::START_FAILOVER_MS;
    assert!(anchor.act_at(true, silent).await);
    let conversation_id = founded_conversation(&anchor.start(&start_id).await);
    let derived = super::starts::start_rows(&start, &anchor.alice.public_key())
        .expect("the start's rows")
        .conversation_id;
    assert_eq!(conversation_id, derived, "the ids derive from the start");
    anchor
        .settle(|| anchor.admits_only(&conversation_id, &bob))
        .await;
    assert_eq!(conversation_count(&anchor.pool).await, before + 1);
}

#[tokio::test]
async fn a_named_desktop_without_the_key_hands_the_start_to_one_that_holds_it() {
    let anchor = Anchor::sharing("private-start-relay").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let created = super::super::scoped::now_ms();
    let keyless = "desktop-keyless";
    let start = anchor.start_naming(keyless, &bob, created).await;
    let start_id = start.id.to_hex();
    let desktops = vec![keyless.to_string(), anchor.device_id()];

    assert!(anchor.act_as(keyless, false, &desktops, created).await);
    assert_eq!(
        anchor.start(&start_id).await.state,
        ganbaru_collaboration::PrivateStartState::Passed {
            by: vec![keyless.to_string()]
        },
        "the named desktop passes the start instead of failing it"
    );
    assert!(
        !anchor.act_as(keyless, false, &desktops, created).await,
        "a desktop that passed the start leaves it"
    );
    let records = crate::contacts::collaboration::load(&anchor.pool)
        .await
        .expect("load the records");
    let authorization = anchor.authorization().await;
    assert_eq!(
        super::starts::start_actor(Some(&authorization), &records),
        Some(anchor.device_id())
    );

    assert!(
        anchor.act_at(true, created).await,
        "a desktop holding the key founds it before the failover delay"
    );
    let conversation_id = founded_conversation(&anchor.start(&start_id).await);
    anchor
        .settle(|| anchor.admits_only(&conversation_id, &bob))
        .await;
    assert_eq!(conversation_count(&anchor.pool).await, before + 1);
}

#[tokio::test]
async fn a_start_fails_for_lack_of_the_key_once_every_live_desktop_passed_it() {
    let anchor = Anchor::sharing("private-start-all-keyless").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let created = super::super::scoped::now_ms();
    let start = anchor.start_naming("desktop-a", &bob, created).await;
    let start_id = start.id.to_hex();
    let desktops = vec!["desktop-a".to_string(), "desktop-b".to_string()];

    assert!(anchor.act_as("desktop-a", false, &desktops, created).await);
    assert!(anchor.start(&start_id).await.state.pending());
    assert!(anchor.act_as("desktop-b", false, &desktops, created).await);
    assert_eq!(
        anchor.start(&start_id).await.state,
        ganbaru_collaboration::PrivateStartState::Failed(
            ganbaru_collaboration::StartFailure::KeyUnavailable
        )
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
}

#[tokio::test]
async fn a_lapsed_claim_is_taken_over_and_the_start_is_founded_once() {
    let anchor = Anchor::sharing("private-start-lease").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let created = super::super::scoped::now_ms();
    let start = anchor.start_naming("desktop-silent", &bob, created).await;
    let start_id = start.id.to_hex();
    let lapsed = super::starts::claim_start(&anchor.pool, &start, "desktop-silent", created)
        .await
        .expect("claim the start")
        .expect("the claim wins");
    let stale = super::starts::claim_start(&anchor.pool, &start, &anchor.device_id(), created)
        .await
        .expect("claim from a stale read");
    assert!(stale.is_none(), "a claim from a stale read loses");

    let held = created + ganbaru_collaboration::START_CLAIM_LEASE_MS - 1;
    assert!(
        !anchor.act_at(true, held).await,
        "a live claim is left alone"
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);

    let expired = created + ganbaru_collaboration::START_CLAIM_LEASE_MS;
    assert!(anchor.act_at(true, expired).await);
    let conversation_id = founded_conversation(&anchor.start(&start_id).await);
    assert_eq!(conversation_count(&anchor.pool).await, before + 1);

    // The lapsed desktop's failure lands after the founding and changes nothing.
    let mut late = lapsed.clone();
    late.fail(ganbaru_collaboration::StartFailure::Failed)
        .expect("fail the claimed start");
    assert!(
        !super::starts::move_start(&anchor.pool, &lapsed.state, &late)
            .await
            .expect("move the start")
    );
    // A device that still reads the lapsed claim records the placed founding instead of
    // founding again.
    sqlx::query("UPDATE collaboration_records SET state = ? WHERE key = ? AND kind = 'start'")
        .bind(ganbaru_collaboration::start_row(&lapsed).state)
        .bind(ganbaru_collaboration::start_row(&lapsed).key)
        .execute(&anchor.pool)
        .await
        .expect("restore the lapsed claim");
    let later = expired + ganbaru_collaboration::START_CLAIM_LEASE_MS;
    assert!(anchor.act_at(true, later).await);
    assert_eq!(
        founded_conversation(&anchor.start(&start_id).await),
        conversation_id
    );
    assert_eq!(conversation_count(&anchor.pool).await, before + 1);
}

#[tokio::test]
async fn a_discard_before_the_claim_stops_the_founding() {
    let anchor = Anchor::sharing("private-start-discard-first").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let start = anchor
        .start_naming(&anchor.device_id(), &bob, super::super::scoped::now_ms())
        .await;
    let reference = super::starts::PrivateStartRef {
        project_id: "shared".to_string(),
        start_id: start.id.to_hex(),
    };
    super::starts::discard_start(&anchor.pool, &reference)
        .await
        .expect("discard the start");

    let claimed = super::starts::claim_start(
        &anchor.pool,
        &start,
        &anchor.device_id(),
        super::super::scoped::now_ms(),
    )
    .await
    .expect("claim from the read before the discard");
    assert!(claimed.is_none(), "the discard wins over a later claim");
    assert!(!anchor.act(true).await);
    assert_eq!(
        anchor.start(&reference.start_id).await.state,
        ganbaru_collaboration::PrivateStartState::Discarded
    );
    assert_eq!(conversation_count(&anchor.pool).await, before);
    let listed = anchor.listed().await;
    assert_eq!(listed["starts"], serde_json::json!([]), "{listed}");
}

#[tokio::test]
async fn a_founding_that_lands_after_a_discard_keeps_its_conversation() {
    let anchor = Anchor::sharing("private-start-discard-late").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let before = conversation_count(&anchor.pool).await;
    let start = anchor
        .start_naming(&anchor.device_id(), &bob, super::super::scoped::now_ms())
        .await;
    let start_id = start.id.to_hex();

    assert!(anchor.found_while_discarded(&start_id).await);
    let conversation_id = founded_conversation(&anchor.start(&start_id).await);
    anchor
        .settle(|| anchor.admits_only(&conversation_id, &bob))
        .await;
    assert_eq!(conversation_count(&anchor.pool).await, before + 1);
    let listed = anchor.listed().await;
    assert_eq!(listed["starts"], serde_json::json!([]), "{listed}");
    assert!(
        listed["conversations"]
            .as_array()
            .expect("conversations")
            .iter()
            .any(|conversation| conversation["conversationId"] == conversation_id),
        "{listed}"
    );
}

#[tokio::test]
async fn finished_starts_are_pruned_and_pending_ones_kept() {
    let anchor = Anchor::sharing("private-start-prune").await;
    let bob = PersonKeyPair::generate().expect("bob").1.public_key();
    anchor.invite(bob).await;
    let own = anchor.alice.public_key();
    let now = super::super::scoped::now_ms();
    let retention = ganbaru_collaboration::FINISHED_START_RETENTION_MS;
    let prune = |device: &'static str, at: i64| {
        let pool = anchor.pool.clone();
        async move {
            super::starts::prune_starts(&pool, &own, device, None, at)
                .await
                .expect("prune the starts")
        }
    };
    let founded = anchor.start_naming(&anchor.device_id(), &bob, now).await;
    assert!(anchor.act(true).await);
    let founded_id = founded.id.to_hex();
    founded_conversation(&anchor.start(&founded_id).await);
    let discarded = anchor
        .start_naming("desktop-silent", &bob, now - retention)
        .await;
    let reference = super::starts::PrivateStartRef {
        project_id: "shared".to_string(),
        start_id: discarded.id.to_hex(),
    };
    super::starts::discard_start(&anchor.pool, &reference)
        .await
        .expect("discard the start");
    let waiting = anchor
        .start_naming("desktop-silent", &bob, now - 2 * retention)
        .await;
    let held = |start_id: String| {
        let pool = anchor.pool.clone();
        async move {
            crate::contacts::collaboration::load(&pool)
                .await
                .expect("load the records")
                .starts
                .contains_key(
                    &ganbaru_collaboration::PrivateStartId::from_hex(&start_id).expect("start id"),
                )
        }
    };

    // A desktop keeps the founded start the phone still waits on, and a discarded one inside
    // the retention.
    assert!(!prune("desktop-other", now - 1).await);
    assert!(held(founded_id.clone()).await);
    assert!(held(discarded.id.to_hex()).await);

    // Past the retention the discarded start goes; on the phone, which holds the conversation,
    // the founded one goes too. The waiting start stays however old it is.
    assert!(prune("desktop-other", now).await);
    assert!(!held(discarded.id.to_hex()).await);
    assert!(held(founded_id.clone()).await);
    assert!(prune(PHONE, now).await);
    assert!(!held(founded_id).await);
    assert!(held(waiting.id.to_hex()).await);

    // A start whose requesting device left the personal log goes at once.
    let authorization = anchor.authorization().await;
    let failed = anchor.start_naming("desktop-silent", &bob, now).await;
    let mut refused = failed.clone();
    refused
        .fail(ganbaru_collaboration::StartFailure::NotShared)
        .expect("fail the start");
    assert!(
        super::starts::move_start(&anchor.pool, &failed.state, &refused)
            .await
            .expect("move the start")
    );
    assert!(
        super::starts::prune_starts(&anchor.pool, &own, PHONE, Some(&authorization), now)
            .await
            .expect("prune the starts")
    );
    assert!(!held(failed.id.to_hex()).await);
    assert!(
        held(waiting.id.to_hex()).await,
        "a pending start is kept even when its requesting device left"
    );
}
