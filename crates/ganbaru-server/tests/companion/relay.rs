//! The confined companion as a relay: what devices and people do with one, and how it ends.

use crate::scene::Scene;
use crate::{Failure, bind};
use ganbaru_contacts::PersonKeyPair;
use ganbaru_server::companion::control;
use ganbaru_server::companion::{
    FromCompanion, Refusal, Started, ToCompanion, VaultClaimant, control::Message,
};
use ganbaru_server::identity::RelayIdentity;
use ganbaru_server::server::unix_time_ms;
use ganbaru_sync_contracts::mailbox::{MailboxId, MailboxMessage, MailboxMessageKind};
use ganbaru_sync_contracts::relay::RELAY_NONCE_BYTES;
use ganbaru_sync_contracts::{
    AdminKeyPair, RelayAssetHeader, RelayAssetId, RelayRecordHeader, SpaceId, SpaceKey, WriterId,
};
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::{
    RELAY_AUTH_DOMAIN, RELAY_CHECKPOINT_CHUNK_BYTES, RelayAssetOutcome, RelayCheckpointLocator,
    RelayCheckpointSecret, RelayPushOutcome, RelayRequest, RelayResponse, encode_relay_asset,
    encode_relay_bytes,
};
use ganbaru_sync_replica::relay::{
    Claimant, Connection, RelayCheckpoint, RelayError, RelayProblem, RelayTarget,
    claim_space_authorized, fetch_relay_checkpoint, mailbox,
};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

/// Longest any step of a companion may take.
const STEP_LIMIT: Duration = Duration::from_secs(30);
const EPOCH: u32 = 1;
/// The space of the vault the companion serves.
const VAULT: SpaceId = SpaceId::from_bytes([9; 16]);

/// A companion with the runtime's view of its control socket.
struct Companion {
    process: std::process::Child,
    control: UnixStream,
}

impl Companion {
    fn adopt(started: Started) -> Result<Self, Failure> {
        started.control.set_nonblocking(true)?;
        Ok(Self {
            process: started.child,
            control: UnixStream::from_std(started.control)?,
        })
    }

    async fn next(&mut self) -> Result<Option<FromCompanion>, Failure> {
        Ok(tokio::time::timeout(STEP_LIMIT, control::receive(&mut self.control)).await??)
    }

    async fn expect(&mut self, expected: FromCompanion) -> Result<(), Failure> {
        match self.next().await? {
            Some(message) if message == expected => Ok(()),
            other => Err(format!("{other:?} instead of {expected:?}: {}", self.errors()).into()),
        }
    }

    /// Tells the companion that `admins` may claim.
    async fn follow(&mut self, admins: &[&AdminKeyPair]) -> Result<(), Failure> {
        let admins = admins.iter().map(|admin| admin.public_key()).collect();
        let claimant = VaultClaimant::new(VAULT, admins).ok_or("too many admins")?;
        let message = ToCompanion::Claimant(claimant).encode();
        Ok(self.control.write_all(&message).await?)
    }

    /// Expects the confinement, answers it with `admin`, and returns what the companion says next.
    async fn begin(&mut self, admin: &AdminKeyPair) -> Result<Option<FromCompanion>, Failure> {
        self.expect(FromCompanion::Confined).await?;
        self.follow(&[admin]).await?;
        self.next().await
    }

    /// Expects a start that ends in `ready`.
    async fn resume(&mut self, admin: &AdminKeyPair, ready: FromCompanion) -> Result<(), Failure> {
        match self.begin(admin).await? {
            Some(message) if message == ready => Ok(()),
            other => Err(format!("{other:?} instead of {ready:?}: {}", self.errors()).into()),
        }
    }

    /// Tells the companion to stop, and expects a clean end.
    async fn stop(mut self) -> Result<(), Failure> {
        self.control.write_all(&ToCompanion::Stop.encode()).await?;
        if self.next().await?.is_some() {
            return Err("a stopping companion still spoke".into());
        }
        let status = self.process.wait()?;
        if !status.success() {
            return Err(format!("it ended with {status}: {}", self.errors()).into());
        }
        Ok(())
    }

    /// What the companion printed, once it ended.
    fn errors(&mut self) -> String {
        let _ = self.process.kill();
        let mut text = String::new();
        if let Some(mut errors) = self.process.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut errors, &mut text);
        }
        text
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn block_on<T>(work: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(work)
}

/// Runs a companion of `program` through everything a relay does, kills it, starts it again
/// over the same store, and stops it.
pub fn serve(program: &Path, arguments: &[&str]) -> Result<(), Failure> {
    block_on(async {
        let scene = Scene::new()?;
        let directory = scene.companion();
        let (listener, endpoint) = bind()?;
        let start = || {
            let started =
                ganbaru_server::companion::start(program, arguments, &directory, &listener)?;
            Companion::adopt(started)
        };

        let admin = new_admin()?;
        // The first start finds an empty folder and makes the identity and the store.
        let mut companion = start()?;
        let Some(ready @ FromCompanion::Ready { fingerprint }) = companion.begin(&admin).await?
        else {
            return Err(format!("the first start failed: {}", companion.errors()).into());
        };
        companion.stop().await?;
        let identity = RelayIdentity::load_or_create(&directory)?;
        if identity.fingerprint_bytes() != fingerprint {
            return Err("it reported the fingerprint of another identity".into());
        }

        let target = RelayTarget {
            endpoints: vec![endpoint],
            certificate_fingerprint: fingerprint,
        };

        let mut companion = start()?;
        companion.resume(&admin, ready).await?;
        let space = SharedSpace::new(1)?;
        let used = async {
            space.claim(&target, &admin).await?;
            space.push(&target).await?;
            space.pull(&target).await?;
            space.exchange_asset(&target).await?;
            space.exchange_checkpoint(&target).await?;
            exchange_message(&target, &admin).await?;
            // A stranger claims nothing, and neither does an admin that was removed.
            refuses_claims(&target, &new_admin()?).await?;
            companion.follow(&[]).await?;
            refuses_claims(&target, &admin).await
        };
        if let Err(error) = used.await {
            return Err(format!("{error}; the companion said: {}", companion.errors()).into());
        }

        // Killed in the middle of its life, it leaves a journal for the next one to recover.
        companion.process.kill()?;
        companion.process.wait()?;
        if companion.next().await?.is_some() {
            return Err("a killed companion still spoke".into());
        }
        let mut companion = start()?;
        companion.resume(&admin, ready).await?;
        space.pull(&target).await?;

        companion.stop().await?;

        // A companion whose anchor is gone ends by itself.
        let mut companion = start()?;
        companion.resume(&admin, ready).await?;
        companion.control.shutdown().await?;
        let ended = companion.process.wait()?;
        if !ended.success() {
            return Err(format!("without an anchor it ended with {ended}").into());
        }
        Ok(())
    })
}

/// Expects a companion that reports `refusal`, serves nothing, and ends with a failure.
pub fn refuses(started: Started, endpoint: &str, refusal: Refusal) -> Result<(), Failure> {
    block_on(async {
        // The connection waits in the queue of the listener until somebody takes it.
        let waiting = tokio::net::TcpStream::connect(endpoint).await?;
        let mut companion = Companion::adopt(started)?;
        companion.expect(FromCompanion::Refused(refusal)).await?;
        if let Some(message) = companion.next().await? {
            return Err(format!("it still said {message:?}").into());
        }
        let status = companion.process.wait()?;
        if status.success() {
            return Err("it ended as if it had served".into());
        }
        let mut byte = [0; 1];
        match waiting.try_read(&mut byte) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            other => return Err(format!("somebody answered the connection: {other:?}").into()),
        }
        println!("  {}", companion.errors().trim_end());
        Ok(())
    })
}

/// Expects that `admin` can neither claim a space nor create a mailbox.
async fn refuses_claims(target: &RelayTarget, admin: &AdminKeyPair) -> Result<(), Failure> {
    let refused = |outcome: Result<(), RelayError>| match outcome {
        Err(error) if error.problem == RelayProblem::AdminRefused => Ok(()),
        other => Err(Failure::from(format!(
            "a claim without the right ended with {other:?}"
        ))),
    };
    let space = SharedSpace::new(4)?;
    refused(space.try_claim(target, admin).await)?;
    let (_, owner) = PersonKeyPair::generate().map_err(|error| format!("{error:?}"))?;
    let id = MailboxId::generate().map_err(|error| format!("{error:?}"))?;
    let owner_key = mailbox::person_owner_key(&owner, &id).map_err(failed("owner key"))?;
    let claimant = Claimant {
        space: VAULT,
        admin,
    };
    let loopback = LoopbackPolicy::Allow;
    refused(mailbox::create_mailbox_authorized(target, id, loopback, &claimant, &owner_key).await)
}

fn new_admin() -> Result<AdminKeyPair, Failure> {
    let (_, admin) = AdminKeyPair::generate().map_err(|error| format!("{error:?}"))?;
    Ok(admin)
}

/// A space with one writer, as its devices know it.
struct SharedSpace {
    id: SpaceId,
    key: SpaceKey,
    admin: AdminKeyPair,
    writer: WriterId,
}

fn expect_response(response: &RelayResponse, expected: &RelayResponse) -> Result<(), Failure> {
    if response == expected {
        Ok(())
    } else {
        Err(format!("the relay answered {response:?} instead of {expected:?}").into())
    }
}

impl SharedSpace {
    fn new(id: u8) -> Result<Self, Failure> {
        Ok(Self {
            id: SpaceId::from_bytes([id; 16]),
            key: SpaceKey::generate(EPOCH).map_err(|error| format!("{error:?}"))?,
            admin: new_admin()?,
            writer: WriterId::from_bytes([2; 16]),
        })
    }

    async fn claim(&self, target: &RelayTarget, vault_admin: &AdminKeyPair) -> Result<(), Failure> {
        self.try_claim(target, vault_admin)
            .await
            .map_err(failed("claim"))
    }

    async fn try_claim(
        &self,
        target: &RelayTarget,
        vault_admin: &AdminKeyPair,
    ) -> Result<(), RelayError> {
        claim_space_authorized(
            target,
            self.id,
            LoopbackPolicy::Allow,
            &Claimant {
                space: VAULT,
                admin: vault_admin,
            },
            &self.key,
            &self.admin,
            &[self.admin.public_key()],
        )
        .await
    }

    async fn connect(&self, target: &RelayTarget) -> Result<Connection, Failure> {
        let mut connection = Connection::open(target, self.id, LoopbackPolicy::Allow)
            .await
            .map_err(|error| format!("connect: {error}"))?;
        connection
            .hello()
            .await
            .map_err(|error| format!("hello: {error}"))?;
        let key = self
            .key
            .relay_access_key(&self.id)
            .map_err(|error| format!("{error:?}"))?;
        let signature = key.sign(RELAY_AUTH_DOMAIN, &connection.binding().auth_payload(EPOCH));
        let request = RelayRequest::Auth {
            epoch: EPOCH,
            signature: encode_relay_bytes(&signature),
        };
        match connection.request(&request).await {
            Ok(RelayResponse::Authenticated { .. }) => Ok(connection),
            other => Err(format!("authenticate: {other:?}").into()),
        }
    }

    fn record(&self) -> Vec<u8> {
        let mut record = RelayRecordHeader {
            space: self.id,
            writer: self.writer,
            seq: 1,
            epoch: EPOCH,
        }
        .encode()
        .to_vec();
        record.extend_from_slice(&[7; RELAY_NONCE_BYTES]);
        record.extend_from_slice(&[8; 600]);
        record
    }

    async fn push(&self, target: &RelayTarget) -> Result<(), Failure> {
        let request = RelayRequest::Push {
            records: vec![encode_relay_bytes(&self.record())],
        };
        let response = self.connect(target).await?.request(&request).await;
        let expected = RelayResponse::Pushed {
            outcomes: vec![RelayPushOutcome::Stored],
        };
        expect_response(
            &response.map_err(|error| format!("push: {error}"))?,
            &expected,
        )
    }

    async fn pull(&self, target: &RelayTarget) -> Result<(), Failure> {
        let request = RelayRequest::Pull { have: Vec::new() };
        let response = self.connect(target).await?.request(&request).await;
        let expected = RelayResponse::Records {
            records: vec![encode_relay_bytes(&self.record())],
            behind_floor: Vec::new(),
            more: false,
        };
        expect_response(
            &response.map_err(|error| format!("pull: {error}"))?,
            &expected,
        )
    }

    async fn exchange_asset(&self, target: &RelayTarget) -> Result<(), Failure> {
        let asset = RelayAssetId::from_bytes([3; 32]);
        let mut chunk = RelayAssetHeader {
            space: self.id,
            asset,
            epoch: EPOCH,
            index: 0,
            count: 1,
        }
        .encode()
        .to_vec();
        chunk.extend_from_slice(&[9; RELAY_NONCE_BYTES]);
        chunk.extend_from_slice(&[4; 4096]);
        let sent = encode_relay_bytes(&chunk);
        let mut connection = self.connect(target).await?;
        let stored = connection
            .request(&RelayRequest::AssetPut {
                chunk: sent.clone(),
            })
            .await
            .map_err(|error| format!("store asset: {error}"))?;
        let expected = RelayResponse::AssetStored {
            outcome: RelayAssetOutcome::Stored,
        };
        expect_response(&stored, &expected)?;
        let fetched = connection
            .request(&RelayRequest::AssetGet {
                asset: encode_relay_asset(asset.as_bytes()),
                index: 0,
            })
            .await
            .map_err(|error| format!("fetch asset: {error}"))?;
        expect_response(&fetched, &RelayResponse::AssetChunk { chunk: sent })
    }

    async fn exchange_checkpoint(&self, target: &RelayTarget) -> Result<(), Failure> {
        let bytes = vec![5; 100_000];
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        let checkpoint = RelayCheckpoint {
            locator: RelayCheckpointLocator::generate()?,
            secret: RelayCheckpointSecret::generate()?,
            digest,
            size: bytes.len() as u64,
        };
        let mut connection = self.connect(target).await?;
        let offer = RelayRequest::CheckpointOffer {
            locator: checkpoint.locator.to_text(),
            secret_digest: encode_relay_bytes(&checkpoint.secret.digest()),
            size: checkpoint.size,
            digest: encode_relay_bytes(&digest),
        };
        match connection.request(&offer).await {
            Ok(RelayResponse::CheckpointOffered) => {}
            other => return Err(format!("offer checkpoint: {other:?}").into()),
        }
        let mut offset = 0;
        for part in bytes.chunks(RELAY_CHECKPOINT_CHUNK_BYTES) {
            let put = RelayRequest::CheckpointPut {
                locator: checkpoint.locator.to_text(),
                offset,
                data: encode_relay_bytes(part),
            };
            offset += part.len() as u64;
            match connection.request(&put).await {
                Ok(RelayResponse::CheckpointStored { .. }) => {}
                other => return Err(format!("store checkpoint: {other:?}").into()),
            }
        }
        let fetched = fetch_relay_checkpoint(target, LoopbackPolicy::Allow, &checkpoint)
            .await
            .map_err(|error| format!("fetch checkpoint: {error}"))?;
        if fetched == bytes {
            Ok(())
        } else {
            Err("another checkpoint came back".into())
        }
    }
}

/// Leaves a message in a new mailbox as one person and takes it as the other.
async fn exchange_message(target: &RelayTarget, admin: &AdminKeyPair) -> Result<(), Failure> {
    let person = || PersonKeyPair::generate().map_err(|error| format!("{error:?}"));
    let ((_, sender), (_, owner)) = (person()?, person()?);
    let id = MailboxId::generate().map_err(|error| format!("{error:?}"))?;
    let owner_key = mailbox::person_owner_key(&owner, &id).map_err(failed("owner key"))?;
    let loopback = LoopbackPolicy::Allow;
    let claimant = Claimant {
        space: VAULT,
        admin,
    };
    mailbox::create_mailbox_authorized(target, id, loopback, &claimant, &owner_key)
        .await
        .map_err(failed("create mailbox"))?;
    let message = MailboxMessage::new(
        MailboxMessageKind::ContactRequest,
        sender.public_key(),
        unix_time_ms(),
        b"hello".to_vec(),
    )
    .map_err(|error| format!("{error:?}"))?;
    let sealed = mailbox::seal_for_contact(
        &message,
        &sender,
        &id,
        &owner.encryption_key_pair().public_key(),
    )
    .map_err(failed("seal message"))?;
    mailbox::deposit_message(target, id, loopback, &sealed)
        .await
        .map_err(failed("leave message"))?;
    let mut inbox = mailbox::MailboxConnection::open(target, id, loopback)
        .await
        .map_err(failed("open mailbox"))?;
    inbox
        .authenticate(&owner_key)
        .await
        .map_err(failed("authenticate in mailbox"))?;
    let page = inbox.poll(0).await.map_err(failed("take messages"))?;
    match page.entries.as_slice() {
        [entry]
            if entry
                .sealed
                .as_ref()
                .is_ok_and(|came| came.encode() == sealed.encode()) =>
        {
            Ok(())
        }
        other => Err(format!("{} messages came back", other.len()).into()),
    }
}

/// Names the step an error comes from.
fn failed<E: std::fmt::Display>(step: &'static str) -> impl FnOnce(E) -> Failure {
    move |error| format!("{step}: {error}").into()
}
