//! Two people, each with a desktop and a vault of their own, over the member listener and
//! a relay mailbox: the inviter issues an invitation against the real authorization log and
//! sends it through the invitee's mailbox, the invitee accepts with its real device, TLS, and
//! encryption keys, the inviter sequences the enrollment, and the invitee's join pass fetches,
//! imports, and confirms the checkpoint. Edits then move both ways, and once the inviter
//! removes the person, the removed device receives nothing new and purges the space.
//!
//! The inviter side of the mailbox join (polling, answering the acceptance, sequencing) is
//! driven from here, since no service step runs it yet.

#[cfg(desktop)]
mod chat;
mod notes;
mod projects;
mod rejoin;
#[cfg(desktop)]
mod relay_proposals;
#[cfg(desktop)]
mod relay_removal;

use super::*;
use crate::authority;
use crate::keys::ensure_encryption_key;
use crate::peers::admission::MemberRefusal;
use crate::relay::mailbox::{
    MailboxConnection, MailboxInbox, create_mailbox, create_mailbox_authorized, deposit_message,
};
use crate::relay::{Claimant, fetch_relay_checkpoint};
use crate::service::hubs::member_hub;
use crate::service::join::{load_records, save_records};
use crate::service::peers::member_admission;
use crate::service::resends;
use crate::service::{
    ProposalOrigin, SpaceProposal, TAKE_GRACE_MS, TransferProgress, TransferRequest,
};
use crate::writer::ensure_device_key as ensure_stored_device_key;
use ganbaru_collaboration::limits::MIN_REGRANT_SPACING_MS;
use ganbaru_collaboration::{
    AcceptingDevice, AnchorAddress, CollaborationError, CollaborationRecords, Honored,
    InvitationDraft, InvitationId, InvitationLedger, InviteeStanding, InviterDevice,
    InviterStanding, Issued, JoinEnd, JoinStatus, Receipt, SenderStanding, ShareableScopes,
    checkpoint_grant_message, invitation_message, read_acceptance,
};
use ganbaru_contacts::TrustKind;
use ganbaru_sync_contracts::mailbox::{MailboxId, MailboxMessage, mailbox_owner_key};
use ganbaru_sync_contracts::{
    AdminPublicKey, Capabilities, DeviceCertificate, DeviceKind, EncryptionKeyPair, PersonRemove,
    Proposal, ProposalRejection, ScopeKind, SignedProposal, sign_device_certificate,
    sign_device_proposal,
};
use ganbaru_sync_network::pairing::certificate_fingerprint;
use std::collections::BTreeSet;

const ALICE: &str = "device-alice";
const BOB: &str = "device-bob";
const ALICE_VAULT: &str = "vault-alice";
const BOB_VAULT: &str = "vault-bob";
const ALICE_SEED: [u8; 32] = [21; 32];
const BOB_SEED: [u8; 32] = [22; 32];
/// A LAN address the invitation names for its anchor; the network routes by certificate.
const ANCHOR_ENDPOINT: &str = "192.168.50.2:43821";
const DAY_MS: i64 = 86_400_000;

/// The origin of a proposal `device_id` sent on a link it authenticated.
fn direct(device_id: &str) -> ProposalOrigin {
    ProposalOrigin::Direct {
        device_id: device_id.to_string(),
    }
}

fn now_ms() -> i64 {
    i64::try_from(crate::now_ms().expect("clock")).expect("clock range")
}

/// Whether a forged operation ending in `state` stays off the replica: held, or waiting behind
/// an earlier forged operation of the same chain that is held when `blocked`.
fn refused(state: &str, blocked: bool) -> bool {
    state == "held" || (blocked && state == "waiting")
}

/// One dial a device made over the network: who dialed, the endpoints and certificate it
/// asked for, what it sent, and the answer it got, when one came.
#[derive(Clone, Debug)]
struct Dial {
    caller: String,
    endpoints: Vec<String>,
    fingerprint: String,
    request: ControlMessage,
    answer: Option<ControlMessage>,
}

impl Dial {
    /// Whether the dial asked for the certificate `target` at `endpoint`.
    fn reached(&self, target: &str, endpoint: &str) -> bool {
        self.fingerprint == target && self.endpoints.iter().any(|named| named == endpoint)
    }

    /// The operations the answer carried to the caller.
    fn ops(&self) -> usize {
        match &self.answer {
            Some(ControlMessage::SyncOps { ops, .. }) => ops.len(),
            _ => 0,
        }
    }
}

/// Every device of a test, reachable by the certificate fingerprint a dial pins.
#[derive(Default)]
struct Network {
    devices: Arc<Mutex<Vec<Device>>>,
    /// Devices whose listener answers no dial.
    offline: Arc<Mutex<BTreeSet<String>>>,
    /// Every dial made, in order.
    dials: Arc<Mutex<Vec<Dial>>>,
}

impl Network {
    fn dialer(&self) -> Arc<dyn SyncDialer> {
        Arc::new(NetworkDialer {
            devices: self.devices.clone(),
            offline: self.offline.clone(),
            dials: self.dials.clone(),
        })
    }

    /// The dials made so far.
    fn dials(&self) -> Vec<Dial> {
        self.dials.lock().expect("network").clone()
    }

    /// The dials `caller` made from the `from`th dial of the log on.
    fn dials_by(&self, caller: &Device, from: usize) -> Vec<Dial> {
        let caller = fingerprint_of(caller);
        self.dials()
            .into_iter()
            .skip(from)
            .filter(|dial| dial.caller == caller)
            .collect()
    }

    /// Makes the listener of `device_id` answer no dial, or answer again.
    fn set_offline(&self, device_id: &str, offline: bool) {
        let mut set = self.offline.lock().expect("network");
        if offline {
            set.insert(device_id.to_string());
        } else {
            set.remove(device_id);
        }
    }

    fn attach(&self, device: &Device) {
        self.devices.lock().expect("network").push(device.clone());
    }
}

impl Drop for Network {
    /// Each device's dialer holds the network, so the devices are let go here and their
    /// directories removed.
    fn drop(&mut self) {
        if let Ok(mut devices) = self.devices.lock() {
            devices.clear();
        }
    }
}

/// The certificate fingerprint `device` presents to a dial.
fn fingerprint_of(device: &Device) -> String {
    certificate_fingerprint(
        device
            .host
            .pairing()
            .certificate()
            .expect("certificate")
            .as_ref(),
    )
}

/// The member listener of each device: a dial reaches the device whose certificate it pins,
/// is admitted against that device's selected logs as the listener admits the dialer's
/// certificate, and is answered by its member hub, which runs a pass whenever it asks for one.
/// Each dial is logged with the endpoints and certificate it asked for.
struct NetworkDialer {
    devices: Arc<Mutex<Vec<Device>>>,
    offline: Arc<Mutex<BTreeSet<String>>>,
    dials: Arc<Mutex<Vec<Dial>>>,
}

impl NetworkDialer {
    fn presenting(&self, fingerprint: &str) -> Option<Device> {
        self.devices
            .lock()
            .expect("network")
            .iter()
            .find(|device| fingerprint_of(device) == fingerprint)
            .cloned()
    }

    async fn route(
        &self,
        caller: &str,
        fingerprint: &str,
        message: ControlMessage,
    ) -> Result<ControlMessage, String> {
        let target = self
            .presenting(fingerprint)
            .ok_or_else(|| "no listener presents the pinned certificate".to_string())?;
        if self
            .offline
            .lock()
            .expect("network")
            .contains(&target.host.0.device_id)
        {
            return Err("the listener is offline".to_string());
        }
        let admission = member_admission(&target.host)
            .await?
            .ok_or_else(|| "sync does not run on the listener".to_string())?;
        if let Err(refusal) = admission.request(caller, &message) {
            return Ok(ControlMessage::Error {
                code: refusal.code().to_string(),
                message: refusal.describe().to_string(),
                retryable: refusal.retryable(),
            });
        }
        let hub = member_hub(&target.host, &target.runtime);
        let response = hub.respond(message);
        tokio::pin!(response);
        loop {
            tokio::select! {
                answer = &mut response => return Ok(answer),
                () = target.runtime.now.notified() => target.pass_unless_running().await,
            }
        }
    }
}

impl SyncDialer for NetworkDialer {
    fn coordinator<'a>(
        &'a self,
        _manager: &'a PairingManager,
        _message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async { Err("no coordinator".to_string()) })
    }

    fn member<'a>(
        &'a self,
        manager: &'a PairingManager,
        endpoints: &'a [String],
        fingerprint: &'a str,
        message: ControlMessage,
    ) -> DialFuture<'a> {
        Box::pin(async move {
            let caller = certificate_fingerprint(manager.certificate()?.as_ref());
            let result = self.route(&caller, fingerprint, message.clone()).await;
            self.dials.lock().expect("network").push(Dial {
                caller,
                endpoints: endpoints.to_vec(),
                fingerprint: fingerprint.to_string(),
                request: message,
                answer: result.as_ref().ok().cloned(),
            });
            result
        })
    }
}

/// A person's relay mailbox, opened with a key only that person holds.
struct Mailbox {
    relay: RelayTarget,
    id: MailboxId,
    seed: [u8; 32],
    keys: EncryptionKeyPair,
    inbox: MailboxInbox,
    read_through: u64,
}

impl Mailbox {
    /// A mailbox of the person `seed` derives, whose vault is on `device`. A relay beside a full
    /// copy opens it on the authority of the vault's admin key, any other relay with a setup
    /// token.
    async fn create(relay: &TestRelay, seed: [u8; 32], device: &Device) -> Self {
        if relay.full_copy.is_some() {
            relay.answer_vault_of(device).await;
            return Self::of_vault(&relay.target, seed, device).await;
        }
        let id = MailboxId::generate().expect("mailbox id");
        let token = RelaySetupToken::generate().expect("setup token");
        let lifetime = i64::try_from(RELAY_SETUP_TOKEN_LIFETIME.as_millis()).expect("lifetime");
        relay
            .store
            .add_setup_token(&token, unix_time_ms() + lifetime)
            .await
            .expect("issue setup token");
        let owner = mailbox_owner_key(&seed, &id).expect("owner key");
        create_mailbox(&relay.target, id, LoopbackPolicy::Allow, &token, &owner)
            .await
            .expect("create mailbox");
        Self::opened(&relay.target, id, seed)
    }

    /// A mailbox on the relay at `target`, opened on the authority of the admin key of the vault
    /// on `device`, as on the server that also holds the full copy of that vault.
    async fn of_vault(target: &RelayTarget, seed: [u8; 32], device: &Device) -> Self {
        let id = MailboxId::generate().expect("mailbox id");
        let owner = mailbox_owner_key(&seed, &id).expect("owner key");
        let (space, admin) = personal_admin(device);
        let claimant = Claimant {
            space,
            admin: &admin,
        };
        create_mailbox_authorized(target, id, LoopbackPolicy::Allow, &claimant, &owner)
            .await
            .expect("create mailbox");
        Self::opened(target, id, seed)
    }

    fn opened(relay: &RelayTarget, id: MailboxId, seed: [u8; 32]) -> Self {
        Self {
            relay: relay.clone(),
            id,
            seed,
            keys: EncryptionKeyPair::generate().expect("mailbox key"),
            inbox: MailboxInbox::new(id),
            read_through: 0,
        }
    }

    /// Leaves `message` from `sender` here.
    async fn deliver(&self, sender: &PersonKeyPair, message: &MailboxMessage) {
        let sealed = message
            .seal(sender, &self.id, &self.keys.public_key())
            .expect("seal");
        deposit_message(&self.relay, self.id, LoopbackPolicy::Allow, &sealed)
            .await
            .expect("deposit");
    }

    /// The messages left since the last collection, opened and admitted once.
    async fn collect(&mut self) -> Vec<MailboxMessage> {
        let owner = mailbox_owner_key(&self.seed, &self.id).expect("owner key");
        let mut connection = MailboxConnection::open(&self.relay, self.id, LoopbackPolicy::Allow)
            .await
            .expect("open mailbox");
        connection.authenticate(&owner).await.expect("authenticate");
        let page = connection.poll(self.read_through).await.expect("poll");
        let mut messages = Vec::new();
        for polled in &page.entries {
            let sealed = polled.sealed.as_ref().expect("framing");
            messages.push(
                self.inbox
                    .admit(sealed, &self.keys, unix_time_ms(), |_| true)
                    .expect("admit"),
            );
        }
        if let Some(last) = page.last_seq() {
            connection.acknowledge(last).await.expect("acknowledge");
            self.read_through = last;
        }
        messages
    }
}

/// One person with a coordinating desktop, a laptop enrolled with it that stays offline, and a
/// mailbox. The link is what turns sync on for the vault; the laptop is enrolled only in the
/// personal space, so no shared space waits on it.
struct Person {
    device: Device,
    laptop: Device,
    seed: [u8; 32],
    vault_id: &'static str,
    mailbox: Mailbox,
}

impl Person {
    /// `relay` is the relay of Alice. Another person's mailbox is on it only when it is not
    /// beside the full copy of her vault, which gives nobody else a mailbox.
    async fn new(
        network: &Network,
        relay: &TestRelay,
        name: &str,
        seed: [u8; 32],
        vault_id: &'static str,
    ) -> Self {
        let device = Device::of_person(name, network.dialer(), true, seed, vault_id).await;
        let laptop = Device::of_person(
            &format!("{name}-laptop"),
            Arc::new(NoDialer),
            true,
            seed,
            vault_id,
        )
        .await;
        network.attach(&device);
        link_to(&device, &laptop, "Laptop").await;
        device.pass().await;
        let home = match &relay.guests {
            Some(guests) if vault_id != ALICE_VAULT => guests,
            _ => relay,
        };
        let mailbox = Mailbox::create(home, seed, &device).await;
        Self {
            device,
            laptop,
            seed,
            vault_id,
            mailbox,
        }
    }

    /// The id of the person's desktop.
    fn id(&self) -> &str {
        self.device.id()
    }

    fn key(&self) -> PersonKeyPair {
        PersonKeyPair::from_seed(&self.seed).expect("person seed")
    }

    /// The installation's device signing key for this person's vault.
    fn device_key(&self) -> ganbaru_sync_contracts::DeviceKeyPair {
        self.device_key_of(&self.device)
    }

    /// The device signing key `device`, one of this person's, holds for the vault.
    fn device_key_of(&self, device: &Device) -> ganbaru_sync_contracts::DeviceKeyPair {
        let keys = device.host.key_store().expect("key store");
        ensure_stored_device_key(keys.as_ref(), self.vault_id).expect("device key")
    }

    /// This device's certificate, signed by the person, with the device, TLS, and encryption
    /// keys the device's own stores hold.
    fn certificate(&self) -> ganbaru_sync_contracts::SignedDeviceCertificate {
        self.certificate_of(&self.device)
    }

    /// The certificate of `device`, one of this person's, as [`Self::certificate`] builds it.
    fn certificate_of(&self, holder: &Device) -> ganbaru_sync_contracts::SignedDeviceCertificate {
        let device = self.device_key_of(holder);
        let keys = holder.host.key_store().expect("key store");
        let encryption =
            ensure_encryption_key(keys.as_ref(), self.vault_id).expect("encryption key");
        let certificate = holder.host.pairing().certificate().expect("certificate");
        sign_device_certificate(
            &DeviceCertificate {
                person_key: self.key().public_key(),
                device_id: holder.host.0.device_id.clone(),
                device_key: device.public_key(),
                tls_fingerprint: ganbaru_sync_contracts::tls_fingerprint(certificate.as_ref()),
                encryption_key: encryption.public_key(),
                device_kind: DeviceKind::Desktop,
                issued_at_ms: now_ms(),
            },
            &self.key(),
        )
        .expect("sign certificate")
    }

    fn ctx(&self, space: SpaceId) -> SpaceContext {
        SpaceContext {
            space,
            person_key: self.key().public_key(),
        }
    }

    async fn view(&self, space: SpaceId) -> ganbaru_sync::AuthorizationView {
        let mut conn = acquire(&self.device.pool).await.expect("connection");
        Engine::vault()
            .authorization(&mut conn, &self.ctx(space))
            .await
            .expect("authorization")
            .expect("the space has a log")
    }

    /// What `person` holds in `space` as this device's selected log leaves it.
    async fn access(
        &self,
        space: SpaceId,
        person: &PersonPublicKey,
    ) -> ganbaru_sync::PersonAccessView {
        let mut conn = acquire(&self.device.pool).await.expect("connection");
        Engine::vault()
            .person_access(&mut conn, &self.ctx(space), person)
            .await
            .expect("person access")
            .expect("the space has a log")
    }

    /// Hands `proposal` to this device's pass, as its listener does, and returns the revision
    /// the anchor sequenced it at.
    async fn sequence(&self, proposal: SignedProposal) -> u64 {
        let answer = self
            .device
            .runtime
            .request_proposal(direct(BOB), proposal)
            .expect("queue proposal");
        self.device.pass().await;
        answer
            .await
            .expect("the pass answered")
            .expect("the proposal reached the anchor")
            .expect("the anchor sequenced the proposal")
    }

    async fn records(&self) -> CollaborationRecords {
        load_records(&self.device.pool)
            .await
            .expect("collaboration records")
    }

    async fn save(&self, records: &CollaborationRecords) {
        save_records(&self.device.pool, records)
            .await
            .expect("save collaboration records");
    }
}

/// Alice's shared project, and the inviting side of her collaboration records.
struct Inviter {
    alice: Person,
    charter: SignedCharter,
    scopes: ShareableScopes,
    /// The relay the invitations name, which carries checkpoint grants.
    relay: Option<Server>,
}

impl Inviter {
    /// Alice founds her personal space and shares the project `shared`.
    async fn new(network: &Network, relay: &TestRelay) -> Self {
        let alice = Person::new(network, relay, ALICE, ALICE_SEED, ALICE_VAULT).await;
        alice.device.add_project("shared", 0).await;
        alice.device.pass().await;
        let answer = alice
            .device
            .runtime
            .request_shared_space(super::project_root("shared"))
            .expect("request shared space");
        alice.device.pass().await;
        let charter = answer
            .await
            .expect("founding answered")
            .expect("found shared space");
        Self {
            alice,
            charter,
            scopes: ShareableScopes::for_tests(&[ScopeKind::Project]),
            relay: None,
        }
    }

    fn space(&self) -> SpaceId {
        self.charter.charter.space
    }

    /// The anchor address of the shared space, read from the selected log of `issuer`.
    async fn anchor(&self, issuer: &Person) -> AnchorAddress {
        let view = issuer.view(self.space()).await;
        let anchor = view
            .devices
            .iter()
            .find(|device| device.device_id == view.anchor_device_id)
            .expect("the log enrolls its anchor");
        AnchorAddress {
            device_id: anchor.device_id.clone(),
            device_key: anchor.device_key,
            tls_fingerprint: anchor.tls_fingerprint,
            endpoints: vec![ANCHOR_ENDPOINT.to_string()],
        }
    }

    /// The standing of `issuer` and of the invitee, read from the issuer's selected log as an
    /// inviter reads them before issuing.
    async fn standings(
        &self,
        issuer: &Person,
        invitee: &PersonPublicKey,
    ) -> (InviterStanding, InviteeStanding) {
        let own = issuer
            .access(self.space(), &issuer.key().public_key())
            .await;
        let theirs = issuer.access(self.space(), invitee).await;
        let invitee = if theirs.member {
            InviteeStanding::Admitted
        } else {
            InviteeStanding::New
        };
        (
            InviterStanding {
                capabilities: own.capabilities,
                access_end_ms: own.expires_at_ms,
            },
            invitee,
        )
    }

    /// Issues an invitation to `invitee` granting `capabilities` from the ledger of `issuer`,
    /// checked against the issuer's standing in its own selected log.
    async fn issue(
        &self,
        issuer: &Person,
        ledger: &mut InvitationLedger,
        invitee: &PersonPublicKey,
        capabilities: Capabilities,
    ) -> Result<Issued, CollaborationError> {
        let (standing, invitee_standing) = self.standings(issuer, invitee).await;
        self.issue_with(
            issuer,
            ledger,
            invitee,
            capabilities,
            standing,
            invitee_standing,
        )
        .await
    }

    async fn issue_with(
        &self,
        issuer: &Person,
        ledger: &mut InvitationLedger,
        invitee: &PersonPublicKey,
        capabilities: Capabilities,
        standing: InviterStanding,
        invitee_standing: InviteeStanding,
    ) -> Result<Issued, CollaborationError> {
        let device = issuer.device_key();
        ledger.issue(
            InvitationDraft {
                charter: self.charter.clone(),
                title: "Shared".to_string(),
                anchor: self.anchor(issuer).await,
                relay: self.relay.clone(),
                capabilities,
                access_end_ms: None,
                invitee: *invitee,
                lifetime_ms: DAY_MS,
            },
            standing,
            invitee_standing,
            InviterDevice {
                device: &device,
                certificate: issuer.certificate(),
            },
            &self.scopes,
            now_ms(),
        )
    }
}

/// Bob receives the invitation `message` in his inbox, accepts it with his device's real
/// keys, records the join his device drives, and returns the acceptance message.
async fn accept(
    bob: &Person,
    message: &MailboxMessage,
    scopes: &ShareableScopes,
) -> MailboxMessage {
    let now = now_ms();
    let mut records = bob.records().await;
    let receipt = records
        .inbox
        .receive(
            message,
            &bob.key().public_key(),
            SenderStanding::Contact {
                invite_trust: TrustKind::UntilRevoked,
                trust_expires_at: None,
            },
            scopes,
            now,
        )
        .expect("receive invitation");
    assert_ne!(receipt, Receipt::Dropped);
    let id = ganbaru_collaboration::read_invitation(message, now)
        .expect("invitation")
        .invitation
        .id;
    let device = bob.device_key();
    let (_, identity) = bob.device.host.pairing().identity().expect("TLS identity");
    let answer = records
        .accept_received(
            &id,
            &bob.key(),
            AcceptingDevice {
                device: &device,
                certificate: bob.certificate(),
                tls_certificate: identity.certificate.to_vec(),
                tls_private_key_pkcs8: identity.private_key.secret_der(),
            },
            now,
        )
        .expect("accept invitation");
    bob.save(&records).await;
    answer
}

async fn join_status(bob: &Person, id: &InvitationId) -> JoinStatus {
    bob.records()
        .await
        .joins
        .get(id)
        .expect("the join is recorded")
        .status
        .clone()
}

async fn holds(person: &Person, space: SpaceId) -> bool {
    let mut conn = acquire(&person.device.pool).await.expect("connection");
    ganbaru_sync::local::space_contexts(&mut conn, person.vault_id)
        .await
        .expect("sync spaces")
        .iter()
        .any(|ctx| ctx.space == space)
}

/// Runs passes on both devices, Bob first since he dials Alice, until `done` holds.
async fn settle_until<F, Fut>(alice: &Person, bob: &Person, what: &str, done: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..SETTLE_ROUNDS {
        bob.device.pass().await;
        alice.device.pass().await;
        if done().await {
            return;
        }
    }
    panic!(
        "{what} never happened: alice {:?}, bob {:?}",
        alice.device.runtime.space_statuses(),
        bob.device.runtime.space_statuses(),
    );
}

/// Bob's kept acceptances of the invitation `id` that are due. One of an earlier invitation may
/// be due again beside it, since its resend follows the clock.
async fn due_acceptances_of(bob: &Person, id: &InvitationId) -> Vec<resends::PendingAcceptance> {
    resends::due_acceptances(&bob.device.pool, now_ms())
        .await
        .expect("kept acceptances")
        .into_iter()
        .filter(|kept| kept.acceptance.acceptance.invitation_id == *id)
        .collect()
}

/// Alice invites Bob with `capabilities` against her live log and sends the invitation
/// through Bob's mailbox; Bob accepts with his real keys and answers through Alice's mailbox;
/// and Alice honors the acceptance once and sequences the enrollment it carries.
async fn enroll(
    inviter: &Inviter,
    bob: &mut Person,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> Issued {
    let alice = &inviter.alice;
    let space = inviter.space();
    let bob_key = bob.key().public_key();
    let mut records = alice.records().await;
    let issued = inviter
        .issue(alice, &mut records.ledger, &bob_key, capabilities)
        .await
        .expect("issue invitation");
    alice.sequence(issued.admit.clone()).await;
    alice.save(&records).await;
    assert!(alice.access(space, &bob_key).await.member);
    let id = issued.invitation.invitation.id;
    bob.mailbox
        .deliver(
            &alice.key(),
            &invitation_message(&issued.invitation, now_ms()).expect("invitation message"),
        )
        .await;

    let delivered = bob.mailbox.collect().await;
    let [invitation] = delivered.as_slice() else {
        panic!("expected one invitation, got {}", delivered.len());
    };
    let answer = accept(bob, invitation, &inviter.scopes).await;
    assert_eq!(join_status(bob, &id).await, JoinStatus::Waiting);
    let mut alice_mailbox = Mailbox::create(relay, ALICE_SEED, &alice.device).await;
    alice_mailbox.deliver(&bob.key(), &answer).await;

    let collected = alice_mailbox.collect().await;
    let [acceptance] = collected.as_slice() else {
        panic!("expected one acceptance, got {}", collected.len());
    };
    let acceptance = read_acceptance(acceptance, now_ms()).expect("read acceptance");
    resends::queue_acceptance(
        &bob.device.pool,
        &alice.key().public_key(),
        &acceptance,
        now_ms(),
    )
    .await
    .expect("keep the acceptance");
    let kept = due_acceptances_of(bob, &id).await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].acceptance, acceptance);
    assert_eq!(kept[0].inviter, alice.key().public_key());
    resends::acceptance_sent(&bob.device.pool, &kept[0], now_ms())
        .await
        .expect("schedule the resend");
    assert!(due_acceptances_of(bob, &id).await.is_empty());

    let mut records = alice.records().await;
    let pool = &alice.device.pool;
    let answer = resends::answer_acceptance(pool, &mut records, &acceptance, now_ms())
        .await
        .expect("honor acceptance");
    let resends::AcceptanceAnswer::First(enrollment) = answer else {
        panic!("the first acceptance is honored first");
    };
    resends::record_grant(pool, &id, now_ms())
        .await
        .expect("record the grant");
    let again = resends::answer_acceptance(pool, &mut records, &acceptance, now_ms())
        .await
        .expect("the same acceptance again");
    assert_eq!(
        again,
        resends::AcceptanceAnswer::ForwardOnly(enrollment.clone())
    );
    assert_eq!(
        records.ledger.accept(&acceptance, now_ms()),
        Ok(Honored::Again(enrollment.clone()))
    );
    alice.sequence(enrollment).await;
    alice.save(&records).await;
    assert_eq!(
        alice.access(space, &bob_key).await.devices,
        vec![bob.device.host.device_id().expect("device id")]
    );
    // Once the log enrolls the device and no grant is due, a repeat sends nothing.
    assert_eq!(
        resends::answer_acceptance(pool, &mut records, &acceptance, now_ms())
            .await
            .expect("the same acceptance after enrollment"),
        resends::AcceptanceAnswer::Settled
    );
    issued
}

/// Bob joins as [`enroll`] leaves him, and his join pass fetches the checkpoint from the
/// invited anchor, imports it, and confirms.
async fn join(
    inviter: &Inviter,
    bob: &mut Person,
    relay: &TestRelay,
    capabilities: Capabilities,
) -> Issued {
    let issued = enroll(inviter, bob, relay, capabilities).await;
    let id = issued.invitation.invitation.id;
    bob.device.host.0.take_applied();
    settle_until(&inviter.alice, bob, "the join", || async {
        matches!(join_status(bob, &id).await, JoinStatus::Joined { .. })
    })
    .await;
    assert!(
        bob.device.host.0.take_applied().contains("projects"),
        "open views are told the joined space's rows arrived"
    );
    assert_eq!(bob.device.count("projects", "shared").await, 1);
    issued
}

/// Runs passes until Bob, whose removal from `space` the anchor already sequenced, ends the
/// join `id` as removed and purges the space. At every round he still holds the space,
/// `task`, which Alice added after the removal, is absent from his rows, and no answer Alice's
/// listener gave him from the removal on carried an operation.
async fn purge_without_new_operations(
    network: &Network,
    alice: &Person,
    bob: &Person,
    (space, id): (SpaceId, &InvitationId),
    task: &str,
) {
    alice.device.pass().await;
    let removed_at = network.dials().len();
    let alice_fingerprint = fingerprint_of(&alice.device);
    let mut purged = false;
    for _ in 0..SETTLE_ROUNDS {
        bob.device.pass().await;
        alice.device.pass().await;
        let dials = network.dials_by(&bob.device, removed_at);
        assert_eq!(
            dials.iter().map(Dial::ops).sum::<usize>(),
            0,
            "Alice's listener sent the removed person operations"
        );
        if !holds(bob, space).await {
            assert!(
                dials
                    .iter()
                    .any(|dial| dial.fingerprint == alice_fingerprint),
                "Bob never dialed Alice after the removal"
            );
            purged = true;
            break;
        }
        assert_eq!(bob.device.count("project_tasks", task).await, 0);
    }
    assert!(purged, "Bob never purged the space");
    assert_eq!(
        join_status(bob, id).await,
        JoinStatus::Ended(JoinEnd::Removed)
    );
}

/// How many operations in `space` stay held on `device`.
async fn held_operations(device: &Device, space: SpaceId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops WHERE space_id = ? AND state = 'held'")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&device.pool)
        .await
        .expect("read held operations")
}

fn capabilities(granted: &[Capabilities]) -> Capabilities {
    Capabilities::from_bits(granted.iter().fold(0, |bits, held| bits | held.bits()))
}

#[test]
fn two_people_join_edit_both_ways_and_a_removed_person_gets_nothing_new_and_purges() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let bob_key = bob.key().public_key();
        let id = issued.invitation.invitation.id;

        // Edits move both ways over the anchor link the joined invitation names.
        alice.device.add_task("shared", "task-alice", 0).await;
        settle_until(alice, &bob, "Alice's task reaching Bob", || async {
            bob.device.count("project_tasks", "task-alice").await == 1
        })
        .await;
        bob.device.add_task("shared", "task-bob", 1).await;
        settle_until(alice, &bob, "Bob's task reaching Alice", || async {
            alice.device.count("project_tasks", "task-bob").await == 1
        })
        .await;

        // Alice's device, holding `manage_members`, removes Bob; his device learns it, ends
        // the join, and purges the space.
        let device = alice.device_key();
        let remove = sign_device_proposal(
            &Proposal {
                space,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonRemove(PersonRemove {
                    person_key: bob_key,
                }),
            },
            &device,
        )
        .expect("sign person removal");
        alice.sequence(remove).await;
        assert!(!alice.access(space, &bob_key).await.member);
        // Bob's kept acceptance, resent or replayed after the removal, gets no answer: no
        // enrollment is forwarded and no grant is sent to a removed person.
        let kept = resends::due_acceptances(&bob.device.pool, i64::MAX)
            .await
            .expect("Bob's kept acceptance");
        let [kept] = kept.as_slice() else {
            panic!("expected Bob's one kept acceptance, got {}", kept.len());
        };
        let mut records = alice.records().await;
        let refused = resends::answer_acceptance(
            &alice.device.pool,
            &mut records,
            &kept.acceptance,
            now_ms(),
        )
        .await
        .expect_err("a removed person's acceptance is refused");
        assert!(refused.contains("no access"), "{refused}");
        alice.device.add_task("shared", "task-after", 2).await;
        bob.device.host.0.take_applied();
        purge_without_new_operations(&network, alice, &bob, (space, &id), "task-after").await;
        assert!(
            bob.device.host.0.take_applied().contains("projects"),
            "open views are told the space's rows are gone"
        );
        for _ in 0..2 {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert_eq!(bob.device.count("project_tasks", "task-after").await, 0);
        assert_eq!(bob.device.count("project_tasks", "task-alice").await, 0);
        assert_eq!(bob.device.count("projects", "shared").await, 0);
        let files = bob.device.host.sync_files(BOB_VAULT).expect("sync files");
        assert!(
            !files
                .stored_spaces()
                .expect("stored spaces")
                .contains(&space)
        );
        // Bob's own personal space is untouched.
        assert!(holds(&bob, SpaceId::personal(BOB_VAULT)).await);
    });
}

/// The issue checks read the inviter's standing from the real log: an admitted person cannot
/// be invited again, a member holding `invite` cannot grant more than it holds or grant
/// management, cannot invite a removed person back without `manage_members`, and the
/// invitation it may issue is one the anchor sequences.
#[test]
fn invitation_issue_checks_hold_against_the_real_authorization_log() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let inviting = capabilities(&[Capabilities::INVITE, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, inviting).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let carol = PersonKeyPair::from_seed(&[23; 32])
            .expect("person seed")
            .public_key();

        let mut ledger = alice.records().await.ledger;
        assert_eq!(
            inviter
                .issue(alice, &mut ledger, &bob.key().public_key(), inviting)
                .await
                .map(|_| ()),
            Err(CollaborationError::AlreadyAdmitted),
        );

        // Bob's own selected log gives him `invite` and `comment` and nothing more.
        let own = bob.access(space, &bob.key().public_key()).await;
        assert_eq!(own.capabilities, inviting);
        let mut ledger = bob.records().await.ledger;
        assert_eq!(
            inviter
                .issue(&bob, &mut ledger, &carol, Capabilities::EDIT_TASKS)
                .await
                .map(|_| ()),
            Err(CollaborationError::AboveOwnAccess),
        );
        assert_eq!(
            inviter
                .issue(&bob, &mut ledger, &carol, Capabilities::MANAGE_MEMBERS)
                .await
                .map(|_| ()),
            Err(CollaborationError::NotPermitted),
        );
        let (standing, _) = inviter.standings(&bob, &carol).await;
        assert_eq!(
            inviter
                .issue_with(
                    &bob,
                    &mut ledger,
                    &carol,
                    Capabilities::COMMENT,
                    standing,
                    InviteeStanding::Removed,
                )
                .await
                .map(|_| ()),
            Err(CollaborationError::NotPermitted),
        );

        // What Bob may grant, the anchor sequences from his device.
        let issued = inviter
            .issue(&bob, &mut ledger, &carol, Capabilities::COMMENT)
            .await
            .expect("issue within own access");
        alice.sequence(issued.admit).await;
        let admitted = alice.access(space, &carol).await;
        assert!(admitted.member);
        assert_eq!(admitted.capabilities, Capabilities::COMMENT);
    });
}

/// Bob cannot reach Alice's anchor when he joins: the invitation names the relay of the
/// space, Alice answers his resent acceptance by having her sync service upload his checkpoint
/// under a one-time grant and sends the grant through his mailbox, and his join pass checks it
/// against his invitation and imports it from the relay, spending the grant. The space
/// stays unusable until Alice's anchor signs its head for his device and leaves it at the relay.
#[test]
fn an_unreachable_anchor_serves_a_relay_grant_and_confirms_the_join_through_the_relay() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let mut inviter = Inviter::new(&network, &relay).await;
        let space = inviter.space();
        name_relay_on(&inviter.alice.device, &relay).await;
        inviter.relay = inviter.alice.view(space).await.server;
        assert_eq!(inviter.relay, Some(relay_server(&relay)));
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        network.set_offline(inviter.alice.id(), true);
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = enroll(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let id = issued.invitation.invitation.id;

        // Without a grant the join waits on the unreachable anchor.
        for _ in 0..2 {
            bob.device.pass().await;
        }
        assert_eq!(join_status(&bob, &id).await, JoinStatus::Waiting);
        assert!(!holds(&bob, space).await);

        // Bob resends his acceptance while he waits. Once the log enrolls his device, Alice
        // answers a repeat with a relay grant, within her regrant budget.
        let acceptance = resends::due_acceptances(&bob.device.pool, i64::MAX)
            .await
            .expect("kept acceptances")
            .remove(0)
            .acceptance;
        // The enrollment helper spent one grant, so the repeat comes after the spacing.
        let resent_at = now_ms() + MIN_REGRANT_SPACING_MS;
        let mut records = alice.records().await;
        let answer =
            resends::answer_acceptance(&alice.device.pool, &mut records, &acceptance, resent_at)
                .await
                .expect("answer the repeated acceptance");
        let resends::AcceptanceAnswer::Grant { device } = answer else {
            panic!("an enrolled device that resends gets a grant, not {answer:?}");
        };
        assert_eq!(device.device_id, bob.id());
        let upload = alice
            .device
            .runtime
            .request_checkpoint_upload(space, device.device_id.clone())
            .expect("queue the upload");
        alice.device.pass().await;
        let granted = upload
            .await
            .expect("the pass answers the upload")
            .expect("the uploaded checkpoint");
        resends::record_grant(&alice.device.pool, &id, resent_at)
            .await
            .expect("record the grant");
        assert_eq!(
            resends::answer_acceptance(&alice.device.pool, &mut records, &acceptance, resent_at)
                .await
                .expect("the same acceptance right after the grant"),
            resends::AcceptanceAnswer::Settled,
            "a grant just sent waits out the regrant spacing"
        );

        // A grant made out to another device does not match the invitation Bob's records hold
        // for his device, and his join pass drops it.
        let stray = granted.grant(id, space, alice.device_key().public_key());
        let stray = checkpoint_grant_message(&stray, &issued.invitation.invitation, now_ms())
            .expect("stray grant message");
        bob.mailbox.deliver(&alice.key(), &stray).await;
        for delivered in bob.mailbox.collect().await {
            bob.device
                .runtime
                .deliver_checkpoint_grant(delivered)
                .expect("deliver the stray grant");
        }
        bob.device.pass().await;
        assert!(!holds(&bob, space).await, "a stray grant imports nothing");

        let grant = granted.grant(id, space, device.device_key);
        let message = checkpoint_grant_message(&grant, &issued.invitation.invitation, now_ms())
            .expect("grant message");
        bob.mailbox.deliver(&alice.key(), &message).await;
        for delivered in bob.mailbox.collect().await {
            bob.device
                .runtime
                .deliver_checkpoint_grant(delivered)
                .expect("deliver the grant");
        }
        bob.device.pass().await;
        assert!(holds(&bob, space).await, "the relay checkpoint is imported");
        assert_eq!(bob.device.count("projects", "shared").await, 1);
        assert!(
            fetch_relay_checkpoint(&relay.target, LoopbackPolicy::Allow, &granted)
                .await
                .is_err(),
            "the grant is spent"
        );
        // The imported space is not usable before the anchor confirms it.
        bob.device.pass().await;
        assert_eq!(join_status(&bob, &id).await, JoinStatus::Waiting);

        // The anchor never answers a dial: its signed head reaches Bob through the relay.
        let dials = network.dials().len();
        settle_until(alice, &bob, "the confirmed join", || async {
            matches!(join_status(&bob, &id).await, JoinStatus::Joined { .. })
        })
        .await;
        alice.device.add_task("shared", "task-alice", 0).await;
        settle_until(alice, &bob, "Alice's task reaching Bob", || async {
            bob.device.count("project_tasks", "task-alice").await == 1
        })
        .await;
        assert!(
            network
                .dials()
                .iter()
                .skip(dials)
                .filter(|dial| dial.fingerprint == fingerprint_of(&alice.device))
                .all(|dial| dial.answer.is_none()),
            "no dial to Alice was answered"
        );
    });
}

/// A proposal Bob's device signs for `space` of the invitation `issued`.
fn bob_proposal(bob: &Person, issued: &Issued, entry: Entry) -> SignedProposal {
    bob_proposal_at(bob, issued, entry, now_ms())
}

/// [`bob_proposal`] signed at `created_at_ms`.
fn bob_proposal_at(
    bob: &Person,
    issued: &Issued,
    entry: Entry,
    created_at_ms: i64,
) -> SignedProposal {
    let device = bob.device_key();
    sign_device_proposal(
        &Proposal {
            space: issued.invitation.invitation.space(),
            charter: issued.invitation.invitation.charter_digest(),
            author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
            created_at_ms,
            entry,
        },
        &device,
    )
    .expect("sign Bob's proposal")
}

/// Hands `proposal` to Alice's anchor pass, as her listener does with one Bob sends, and
/// returns how the anchor answered.
async fn propose_to(alice: &Person, proposal: SignedProposal) -> Result<u64, ProposalRejection> {
    propose_from(alice, direct(BOB), proposal).await
}

/// [`propose_to`] for a proposal that reached Alice by `origin`.
async fn propose_from(
    alice: &Person,
    origin: ProposalOrigin,
    proposal: SignedProposal,
) -> Result<u64, ProposalRejection> {
    let answer = alice
        .device
        .runtime
        .request_proposal(origin, proposal)
        .expect("queue proposal");
    alice.device.pass().await;
    answer
        .await
        .expect("the pass answered")
        .expect("the proposal reached the anchor")
}

/// Once Alice closes the space, its log ends: the anchor refuses a device key Bob's device
/// proposes as final, and Bob's own pass ends his join of the closed space and purges it with
/// the outbox that held the same proposal, so the proposal is never sent and the shared rows
/// leave his device while Alice keeps hers.
#[test]
fn after_a_space_close_device_keys_are_refused_and_the_joined_space_purges() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        alice.device.add_task("shared", "task-alice", 0).await;
        settle_until(alice, &bob, "Alice's task reaching Bob", || async {
            bob.device.count("project_tasks", "task-alice").await == 1
        })
        .await;

        alice
            .device
            .runtime
            .request_stop_sharing(space)
            .expect("request stop sharing");
        // Bob's device stays away meanwhile, so it still holds the space when the log closes. The
        // close waits for the removal, since a space anybody else holds refuses it.
        let bob_key = bob.key().public_key();
        for _ in 0..SETTLE_ROUNDS {
            alice.device.pass().await;
            if alice.access(space, &bob_key).await.devices.is_empty() {
                break;
            }
        }
        queue_close(
            &alice.device,
            ALICE_VAULT,
            space,
            issued.invitation.invitation.charter_digest(),
        );
        for _ in 0..SETTLE_ROUNDS {
            alice.device.pass().await;
            if alice.view(space).await.closed_revision.is_some() {
                break;
            }
        }
        assert!(alice.view(space).await.closed_revision.is_some());

        let keys = bob.device.host.key_store().expect("key store");
        let encryption = ensure_encryption_key(keys.as_ref(), BOB_VAULT).expect("encryption key");
        let device_key = bob_proposal(
            &bob,
            &issued,
            Entry::DeviceKey(ganbaru_sync_contracts::DeviceKey {
                device_id: bob.id().to_string(),
                encryption_key: encryption.public_key(),
                admin_key: None,
            }),
        );
        // The anchor answers the proposal with the final rejection a closed log gives.
        assert_eq!(
            propose_to(alice, device_key.clone()).await,
            Err(ProposalRejection::SpaceClosed)
        );
        let path = crate::service::sync_files(&bob.device.host, BOB_VAULT)
            .expect("sync files")
            .space(&space)
            .outbox_path();
        let outbox = {
            let path = path.clone();
            move || crate::outbox::Outbox::load(&path).expect("Bob's outbox")
        };
        assert!(outbox().add(device_key).expect("queue the device key"));
        assert_eq!(outbox().pending().len(), 1);

        // Bob's own passes learn of the end, end his join of the space, and purge it with its
        // outbox, so the proposal is never sent.
        let from = network.dials().len();
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
            if !path.exists() {
                break;
            }
        }
        let proposed = |from| {
            network
                .dials_by(&bob.device, from)
                .into_iter()
                .filter(|dial| matches!(dial.request, ControlMessage::SyncPropose { .. }))
                .collect::<Vec<_>>()
        };
        assert!(proposed(from).is_empty());
        assert!(
            crate::service::join::load_ended_spaces(
                &bob.device.pool,
                &Engine::vault(),
                bob.vault_id,
                bob.id()
            )
            .await
            .expect("ended spaces")
            .contains(&space)
        );
        assert!(!path.exists());
        assert!(outbox().entries().is_empty());

        let from = network.dials().len();
        for _ in 0..3 {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        // The purged proposal is never sent later.
        assert!(proposed(from).is_empty());
        assert!(outbox().pending().is_empty());
        // The purge took the shared rows from Bob's device, while Alice keeps hers.
        assert_eq!(bob.device.count("project_tasks", "task-alice").await, 0);
        assert_eq!(alice.device.count("project_tasks", "task-alice").await, 1);
    });
}

/// A member who keeps pushing after Alice stopped sharing gets nothing in: the operations
/// Bob's device wrote while the anchor was unreachable, pushed over his admitted link, are
/// refused at admission, since stopping took his device out of the space, and never reach her
/// rows.
#[test]
fn operations_a_member_pushes_after_sharing_stopped_are_refused() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        alice.device.add_task("shared", "task-alice", 0).await;
        settle_until(alice, &bob, "Alice's task reaching Bob", || async {
            bob.device.count("project_tasks", "task-alice").await == 1
        })
        .await;

        // Bob writes while Alice's anchor is unreachable, so his operation stays with him.
        let alice_id = alice.device.host.0.device_id.clone();
        network.set_offline(&alice_id, true);
        bob.device.add_task("shared", "task-late", 1).await;
        bob.device.pass().await;
        network.set_offline(&alice_id, false);
        alice
            .device
            .runtime
            .request_stop_sharing(space)
            .expect("request stop sharing");
        alice.device.pass().await;
        let bob_key = bob.key().public_key();
        assert!(!alice.access(space, &bob_key).await.member);
        assert!(alice.view(space).await.closed_revision.is_none());

        let pulled = member_hub(&bob.device.host, &bob.device.runtime)
            .respond(ControlMessage::SyncPull {
                protocol_version: protocol::PROTOCOL_VERSION,
                space_id: space.to_hex(),
                device_id: alice_id.clone(),
                known: Vec::new(),
                max_bytes: 1 << 20,
            })
            .await;
        let ControlMessage::SyncOps { ops, .. } = pulled else {
            panic!("Bob's hub serves his operations: {pulled:?}");
        };
        assert!(!ops.is_empty());
        let answer = network
            .dialer()
            .member(
                &bob.device.host.pairing(),
                &[],
                &fingerprint_of(&alice.device),
                ControlMessage::SyncPush {
                    protocol_version: protocol::PROTOCOL_VERSION,
                    space_id: space.to_hex(),
                    device_id: bob.id().to_string(),
                    ops,
                },
            )
            .await;
        assert!(
            matches!(
                &answer,
                Ok(ControlMessage::Error { code, .. }) if code == MemberRefusal::Removed.code()
            ),
            "{answer:?}"
        );
        for _ in 0..2 {
            alice.device.pass().await;
        }
        assert_eq!(alice.device.count("project_tasks", "task-late").await, 0);
        assert_eq!(alice.device.count("project_tasks", "task-alice").await, 1);
    });
}

/// Alice stops sharing and invites Carol before any pass ran: the stop takes Bob out, who was
/// in the space when she asked, and Carol, invited after it, stays. Inviting Carol the same way
/// again after a second stop admits her again.
#[test]
fn a_person_invited_right_after_sharing_stopped_stays() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join(&inviter, &mut bob, &relay, Capabilities::COMMENT).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let bob_key = bob.key().public_key();
        let carol = PersonKeyPair::from_seed(&[23; 32])
            .expect("person seed")
            .public_key();
        let runtime = &alice.device.runtime;
        for round in ["first", "second"] {
            runtime
                .request_stop_sharing(space)
                .expect("request stop sharing");
            if round == "second" {
                for _ in 0..4 {
                    alice.device.pass().await;
                }
                assert!(!alice.access(space, &carol).await.member);
            }
            // A ledger without the first invitation, as withdrawing it leaves it.
            let mut records = alice.records().await;
            let admit = inviter
                .issue(alice, &mut records.ledger, &carol, Capabilities::COMMENT)
                .await
                .expect("Alice invites Carol")
                .admit;
            runtime
                .request_space_proposal(space, SpaceProposal::Signed(admit))
                .expect("queue the admission");
            for _ in 0..4 {
                alice.device.pass().await;
            }
            assert!(!alice.access(space, &bob_key).await.member);
            assert!(alice.access(space, &carol).await.member, "{round}");
            assert!(!runtime.stopping(space));
        }
    });
}

/// Bob's device leaves the shared space through a `PersonDeviceRemove` signed by a device of
/// his: the anchor sequences it, Alice's log no longer lists the device, and the device
/// ends its join as removed, purges the space, and receives no later edit.
#[test]
fn a_person_device_removal_takes_the_device_out_of_the_shared_space() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let bob_key = bob.key().public_key();

        let remove = bob_proposal(
            &bob,
            &issued,
            Entry::PersonDeviceRemove(ganbaru_sync_contracts::PersonDeviceRemove {
                person_key: bob_key,
                device_id: bob.id().to_string(),
            }),
        );
        propose_to(alice, remove)
            .await
            .expect("the anchor sequences the device removal");
        assert!(alice.access(space, &bob_key).await.devices.is_empty());

        // The removed device was the only one of Bob's in the space, so it ends the join as
        // removed and purges what it held, receiving nothing new while the purge is pending.
        alice.device.add_task("shared", "task-after", 0).await;
        let id = issued.invitation.invitation.id;
        purge_without_new_operations(&network, alice, &bob, (space, &id), "task-after").await;
    });
}

/// The owner narrows a member's access and the member removes himself through requested space
/// proposals: each device's own pass signs the entry with its key and places it in the
/// outbox, the anchor's pass sequences Alice's at once, and Bob's travels with his next
/// exchange. Setting the member back to a level he held before applies again. Entries other
/// than an access change or a removal are refused up front.
#[test]
fn requested_person_entries_reach_the_anchor_from_the_owner_and_from_a_member() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let bob_key = bob.key().public_key();

        let refused = alice.device.runtime.request_space_proposal(
            space,
            SpaceProposal::Sign(Entry::PersonDeviceRemove(
                ganbaru_sync_contracts::PersonDeviceRemove {
                    person_key: bob_key,
                    device_id: bob.id().to_string(),
                },
            )),
        );
        assert!(refused.is_err());

        let commenting = capabilities(&[Capabilities::COMMENT]);
        alice
            .device
            .runtime
            .request_space_proposal(
                space,
                SpaceProposal::Sign(Entry::PersonAccess(ganbaru_sync_contracts::PersonAccess {
                    person_key: bob_key,
                    capabilities: commenting,
                    expires_at_ms: None,
                })),
            )
            .expect("request the access change");
        alice.device.pass().await;
        assert_eq!(alice.access(space, &bob_key).await.capabilities, commenting);

        // Levels Bob held before apply again, though the outbox still holds their first entries.
        set_access(alice, space, bob_key, editing).await;
        assert_eq!(alice.access(space, &bob_key).await.capabilities, editing);
        set_access(alice, space, bob_key, commenting).await;
        assert_eq!(alice.access(space, &bob_key).await.capabilities, commenting);

        bob.device
            .runtime
            .request_space_proposal(
                space,
                SpaceProposal::Sign(Entry::PersonRemove(ganbaru_sync_contracts::PersonRemove {
                    person_key: bob_key,
                })),
            )
            .expect("request the removal");
        settle_until(alice, &bob, "Alice's log without Bob", || async {
            !alice.access(space, &bob_key).await.member
        })
        .await;
    });
}

/// Once Bob's laptop is live in Alice's space and Bob removes it from his personal log, his
/// desktop's own pass proposes the `PersonDeviceRemove` and carries it to Alice's anchor, which
/// takes the laptop out of the space while the desktop stays.
#[test]
fn a_device_the_invitee_removes_from_the_personal_log_leaves_the_joined_space() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let bob_key = bob.key().public_key();
        let laptop_id = bob.laptop.host.0.device_id.clone();

        // The laptop enrolls in the space as a sibling enrollment would leave it.
        let tls = bob.laptop.host.pairing().identity().expect("laptop TLS").1;
        let proven = ganbaru_sync_contracts::PersonDevice::prove(
            bob.certificate_of(&bob.laptop),
            tls.certificate.to_vec(),
            tls.private_key.secret_der(),
        )
        .expect("prove the laptop certificate");
        let laptop_key = bob.device_key_of(&bob.laptop);
        let enroll = sign_device_proposal(
            &Proposal {
                space,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*laptop_key.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonDevice(proven),
            },
            &laptop_key,
        )
        .expect("sign the laptop enrollment");
        propose_to(alice, enroll)
            .await
            .expect("the anchor enrolls the laptop");
        let mut live = alice.access(space, &bob_key).await.devices;
        live.sort();
        let mut expected = vec![bob.id().to_string(), laptop_id.clone()];
        expected.sort();
        assert_eq!(live, expected);

        // A pass before the personal removal proposes nothing for the live laptop.
        settle_until(alice, &bob, "Bob's copy holding the laptop", || async {
            bob.access(space, &bob_key).await.devices.len() == 2
        })
        .await;
        assert_eq!(alice.access(space, &bob_key).await.devices.len(), 2);

        let removed = bob
            .device
            .runtime
            .request_authority(crate::service::AuthorityAction::Remove(laptop_id.clone()))
            .expect("queue the personal removal");
        bob.device.pass().await;
        removed
            .await
            .expect("the pass answered")
            .expect("the personal log removes the laptop");

        settle_until(alice, &bob, "the laptop leaving the space", || async {
            alice.access(space, &bob_key).await.devices == vec![bob.id().to_string()]
        })
        .await;
        settle_until(alice, &bob, "Bob's copy dropping the laptop", || async {
            bob.access(space, &bob_key).await.devices == vec![bob.id().to_string()]
        })
        .await;
        assert!(matches!(
            join_status(&bob, &issued.invitation.invitation.id).await,
            JoinStatus::Joined { .. }
        ));
        assert!(holds(&bob, space).await, "the desktop keeps the space");
    });
}

/// Whether `caller` dialed the invited anchor endpoint pinning `fingerprint` from the `from`th
/// dial of the log on.
fn dialed_invited_anchor(
    network: &Network,
    caller: &Device,
    from: usize,
    fingerprint: &str,
) -> bool {
    network
        .dials_by(caller, from)
        .iter()
        .any(|dial| dial.reached(fingerprint, ANCHOR_ENDPOINT))
}

/// Bob reaches Alice's anchor at the endpoint his joined invitation names only while the
/// invitation pins the device and certificate the log names. Once the stored invitation pins
/// another certificate, Bob dials neither, receives nothing new, and reports the anchor as
/// unreachable.
#[test]
fn an_invitation_anchor_the_log_does_not_name_is_never_dialed() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let id = issued.invitation.invitation.id;
        let alice_fingerprint = fingerprint_of(&alice.device);
        assert!(dialed_invited_anchor(
            &network,
            &bob.device,
            0,
            &alice_fingerprint
        ));
        assert!(!space_status(&bob.device, space).anchor_unreachable);

        // The stored invitation now pins a certificate the log's anchor does not present.
        let pinned = [0x5a; 32];
        let mut records = bob.records().await;
        let mut received = records.inbox.get(&id).expect("received invitation").clone();
        received.invitation.invitation.anchor.tls_fingerprint = pinned;
        // Alice's device signs the changed invitation, so it is one she could have issued.
        let bytes = received.invitation.encode();
        let unsigned = &bytes[..bytes.len() - received.invitation.signature.len()];
        received.invitation.signature = alice
            .device_key()
            .sign(ganbaru_collaboration::INVITATION_SIGNATURE_DOMAIN, unsigned);
        let row = ganbaru_collaboration::received_row(&received);
        // A signed record is immutable in the store, so the test lifts that guard to tamper.
        sqlx::query("DROP TRIGGER sync_immutable_collaboration_records")
            .execute(&bob.device.pool)
            .await
            .expect("lift the record guard");
        sqlx::query("UPDATE collaboration_records SET record = ? WHERE key = ?")
            .bind(&row.record)
            .bind(&row.key)
            .execute(&bob.device.pool)
            .await
            .expect("pin another certificate");
        records = bob.records().await;
        let stored = &records
            .inbox
            .get(&id)
            .expect("received invitation")
            .invitation;
        assert_eq!(stored.invitation.anchor.tls_fingerprint, pinned);
        assert!(matches!(
            join_status(&bob, &id).await,
            JoinStatus::Joined { .. }
        ));

        let from = network.dials().len();
        alice.device.add_task("shared", "task-after", 0).await;
        for _ in 0..3 {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        let pinned_hex = pinned
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let dials = network.dials_by(&bob.device, from);
        assert!(
            dials
                .iter()
                .all(|dial| dial.fingerprint != alice_fingerprint && dial.fingerprint != pinned_hex),
            "Bob dialed an anchor his invitation does not pin as the log names it: {dials:?}"
        );
        assert_eq!(bob.device.count("project_tasks", "task-after").await, 0);
        assert!(space_status(&bob.device, space).anchor_unreachable);
    });
}

/// A join that ended names no endpoint for its anchor, so a device whose join of a space it
/// still holds ended, before the purge runs, dials no anchor of it.
#[test]
fn a_left_join_names_no_anchor_endpoint_to_dial() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        let issued = join(&inviter, &mut bob, &relay, editing).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let id = issued.invitation.invitation.id;
        let alice_fingerprint = fingerprint_of(&alice.device);
        assert!(dialed_invited_anchor(
            &network,
            &bob.device,
            0,
            &alice_fingerprint
        ));
        let invited = super::super::invited_anchor_endpoints(&bob.device.pool)
            .await
            .expect("invited endpoints");
        assert_eq!(
            invited.values().cloned().collect::<Vec<_>>(),
            vec![vec![ANCHOR_ENDPOINT.to_string()]]
        );

        let mut records = bob.records().await;
        records.joins.get_mut(&id).expect("the join").status = JoinStatus::Ended(JoinEnd::Left);
        bob.save(&records).await;
        assert_eq!(
            join_status(&bob, &id).await,
            JoinStatus::Ended(JoinEnd::Left)
        );
        assert!(holds(&bob, space).await);
        assert!(
            super::super::invited_anchor_endpoints(&bob.device.pool)
                .await
                .expect("invited endpoints")
                .is_empty()
        );

        let from = network.dials().len();
        bob.device.pass().await;
        alice.device.pass().await;
        assert!(!dialed_invited_anchor(
            &network,
            &bob.device,
            from,
            &alice_fingerprint
        ));
        assert!(
            network
                .dials_by(&bob.device, from)
                .iter()
                .all(|dial| dial.fingerprint != alice_fingerprint)
        );
    });
}

const BOB_ENDPOINT: &str = "192.168.50.3:43821";

/// Bob's desktop admin key for `space`, the key his accepted answer names.
async fn taking_key(bob: &Person, space: SpaceId) -> AdminPublicKey {
    crate::service::ensure_space_admin_key(&bob.device.host, bob.vault_id, space)
        .await
        .expect("Bob's admin key of the space")
}

/// The offer Alice's anchor acts on for Bob's desktop, ending at `expires_at_ms`.
fn offer_to(bob: &Person, admin_key: AdminPublicKey, expires_at_ms: i64) -> TransferRequest {
    TransferRequest::Offer {
        candidate: bob.key().public_key(),
        device_id: bob.id().to_string(),
        admin_key,
        endpoints: vec![BOB_ENDPOINT.to_string()],
        expires_at_ms,
    }
}

/// Changes what `person` holds in `space` through the pass of `by`, which signs the entry.
async fn set_access(
    by: &Person,
    space: SpaceId,
    person: PersonPublicKey,
    capabilities: Capabilities,
) {
    by.device
        .runtime
        .request_space_proposal(
            space,
            SpaceProposal::Sign(Entry::PersonAccess(ganbaru_sync_contracts::PersonAccess {
                person_key: person,
                capabilities,
                expires_at_ms: None,
            })),
        )
        .expect("request the access change");
    by.device.pass().await;
}

/// Alice offers her space to Bob, who joined with full access, and Bob takes it: Alice's anchor
/// makes his desktop an admin with the key his answer named, his desktop seals the take, and
/// Alice learns it by dialing him at the endpoint the answer carried. Bob then owns and
/// anchors the space and sequences a later sharing change himself, and Alice is a member with
/// full access.
#[test]
fn an_accepted_transfer_moves_ownership_to_the_candidate_desktop() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join(&inviter, &mut bob, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let alice_key = alice.key().public_key();
        let bob_key = bob.key().public_key();
        let admin_key = taking_key(&bob, space).await;
        let expires_at_ms = now_ms() + DAY_MS;

        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, expires_at_ms))
            .expect("request the offer");
        bob.device
            .runtime
            .request_transfer(space, TransferRequest::Take { expires_at_ms })
            .expect("request the take");
        settle_until(alice, &bob, "Alice's log naming Bob as owner", || async {
            alice.view(space).await.owner == bob_key
        })
        .await;

        let view = alice.view(space).await;
        assert_eq!(view.anchor_device_id, bob.id());
        let access = alice.access(space, &alice_key).await;
        assert!(access.member);
        assert_eq!(access.capabilities, Capabilities::ALL);
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Completed)
        );
        assert_eq!(
            bob.device.runtime.transfer_progress(space),
            Some(TransferProgress::Completed)
        );
        assert!(
            network
                .dials()
                .iter()
                .any(|dial| dial.reached(&fingerprint_of(&bob.device), BOB_ENDPOINT))
        );

        let commenting = capabilities(&[Capabilities::COMMENT]);
        set_access(&bob, space, alice_key, commenting).await;
        assert_eq!(bob.view(space).await.anchor_device_id, bob.id());
        assert_eq!(bob.access(space, &alice_key).await.capabilities, commenting);
        settle_until(alice, &bob, "Bob's change at Alice", || async {
            alice.access(space, &alice_key).await.capabilities == commenting
        })
        .await;
    });
}

/// An offer that expired is never sequenced, and one sequenced before its expiry is withdrawn
/// once the expiry and the take grace passed: Alice's anchor demotes Bob's desktop, and Bob's
/// take of an expired offer never seals.
#[test]
fn an_expired_transfer_offer_lapses_before_and_after_it_was_sequenced() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join(&inviter, &mut bob, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let alice_key = alice.key().public_key();
        let admin_key = taking_key(&bob, space).await;

        let expired = now_ms() - 1;
        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, expired))
            .expect("request the expired offer");
        alice.device.pass().await;
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Lapsed)
        );
        assert!(!authority::is_admin(
            &alice.view(space).await,
            bob.id(),
            &admin_key
        ));

        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, now_ms() + DAY_MS))
            .expect("request the offer");
        alice.device.pass().await;
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Offered)
        );
        assert!(authority::is_admin(
            &alice.view(space).await,
            bob.id(),
            &admin_key
        ));
        settle_until(alice, &bob, "the offer at Bob", || async {
            authority::is_admin(&bob.view(space).await, bob.id(), &admin_key)
        })
        .await;

        let within_grace = now_ms() - 1;
        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, within_grace))
            .expect("request the offer within its grace");
        alice.device.pass().await;
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Offered)
        );

        let past_grace = now_ms() - TAKE_GRACE_MS - 1;
        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, past_grace))
            .expect("request the offer past its grace");
        bob.device
            .runtime
            .request_transfer(
                space,
                TransferRequest::Take {
                    expires_at_ms: past_grace,
                },
            )
            .expect("request the take");
        settle_until(alice, &bob, "the demotion at Bob", || async {
            !authority::is_admin(&bob.view(space).await, bob.id(), &admin_key)
                && alice.device.runtime.transfer_progress(space) == Some(TransferProgress::Lapsed)
        })
        .await;
        assert_eq!(
            bob.device.runtime.transfer_progress(space),
            Some(TransferProgress::Lapsed)
        );
        let view = alice.view(space).await;
        assert_eq!(view.owner, alice_key);
        assert_eq!(view.anchor_device_id, alice.id());
    });
}

/// A candidate narrowed before the offer is never offered the space, and one narrowed after it
/// loses the offer: Alice's anchor demotes Bob's desktop, and his take never seals.
#[test]
fn a_narrowed_candidate_is_refused_before_and_after_the_offer() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        join(&inviter, &mut bob, &relay, Capabilities::ALL).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        let alice_key = alice.key().public_key();
        let bob_key = bob.key().public_key();
        let admin_key = taking_key(&bob, space).await;
        let expires_at_ms = now_ms() + DAY_MS;
        let commenting = capabilities(&[Capabilities::COMMENT]);
        // The outbox takes an entry equal to one it holds as already placed, so the second
        // narrowing differs from the first.
        let editing = capabilities(&[Capabilities::COMMENT, Capabilities::EDIT_NOTES]);

        set_access(alice, space, bob_key, commenting).await;
        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, expires_at_ms))
            .expect("request the offer");
        alice.device.pass().await;
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Lapsed)
        );
        assert!(!authority::is_admin(
            &alice.view(space).await,
            bob.id(),
            &admin_key
        ));

        set_access(alice, space, bob_key, Capabilities::ALL).await;
        alice.device.runtime.end_transfer(space);
        alice
            .device
            .runtime
            .request_transfer(space, offer_to(&bob, admin_key, expires_at_ms))
            .expect("request the offer again");
        alice.device.pass().await;
        assert_eq!(
            alice.device.runtime.transfer_progress(space),
            Some(TransferProgress::Offered)
        );

        set_access(alice, space, bob_key, editing).await;
        alice.device.pass().await;
        settle_until(alice, &bob, "the narrowing and demotion at Bob", || async {
            let view = bob.view(space).await;
            !authority::is_admin(&view, bob.id(), &admin_key)
                && bob.access(space, &bob_key).await.capabilities == editing
                && alice.device.runtime.transfer_progress(space) == Some(TransferProgress::Lapsed)
        })
        .await;
        bob.device
            .runtime
            .request_transfer(space, TransferRequest::Take { expires_at_ms })
            .expect("request the take");
        bob.device.pass().await;
        alice.device.pass().await;
        assert_ne!(
            bob.device.runtime.transfer_progress(space),
            Some(TransferProgress::Completed)
        );
        let view = alice.view(space).await;
        assert_eq!(view.owner, alice_key);
        assert_eq!(view.anchor_device_id, alice.id());
    });
}

#[cfg(desktop)]
mod child_enrollment;
