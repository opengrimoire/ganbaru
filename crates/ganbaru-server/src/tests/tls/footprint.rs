//! The memory of a relay process, recorded and never asserted:
//! `GANBARU_SERVER_BINARY=<release binary> cargo test -p ganbaru-server --lib footprint -- --ignored --nocapture --test-threads=1`.

use super::*;
use crate::identity::RelayIdentity;
use crate::setup;
use crate::tests::process::ServerProcess;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// How long the process settles before each reading.
const SETTLE: Duration = Duration::from_secs(5);
/// Records stored before the readings, each of [`RECORD_BYTES`].
pub(crate) const RECORDS: u64 = 2_100;
const RECORD_BYTES: usize = 879;
/// Connections held in a wait, or sending at the same time.
pub(crate) const CONNECTIONS: usize = 10;

/// A space on a relay that runs as its own process, and the way in for its devices.
pub(crate) struct ServedSpace {
    address: SocketAddr,
    fingerprint: String,
    space: SpaceId,
    key: RelayAccessKeyPair,
}

impl ServedSpace {
    /// The space on the relay at `address`, not claimed yet.
    fn new(address: SocketAddr, fingerprint: String) -> Self {
        let space = space_id(1);
        Self {
            address,
            fingerprint,
            space,
            key: access(&space, 1),
        }
    }

    /// Claims the space in the database of a running companion, as `signer`, an admin of the
    /// vault `claimant` that companion answers.
    pub(crate) async fn claimed_for(
        address: SocketAddr,
        fingerprint: String,
        database: &Path,
        claimant: SpaceId,
        signer: AdminPublicKey,
    ) -> Self {
        let served = Self::new(address, fingerprint);
        let store = RelayStore::open(database, RetentionPolicy::default())
            .await
            .unwrap();
        let claim = ClaimRequest {
            space: served.space,
            authority: ClaimAuthority::Claimant {
                space: claimant,
                signer,
            },
            epoch: 1,
            access_key: served.key.public_key(),
            admins: &[admin().public_key()],
            counter: 1,
        };
        store.claim(&claim, unix_time_ms()).await.unwrap();
        store.close().await;
        served
    }

    /// A proven connection. The server counts a waiting connection that its device dropped until
    /// the wait is over, so a refusal is tried again.
    async fn connect(&self) -> Client {
        for _ in 0..CONNECT_ATTEMPTS {
            let mut client = Client::connect_to(self.address, &self.fingerprint).await;
            client.hello(self.space).await;
            let answer = client.auth(self.space, 1, &self.key).await;
            if matches!(answer, RelayResponse::Authenticated { .. }) {
                return client;
            }
            tokio::time::sleep(CONNECT_PAUSE).await;
        }
        panic!("the server takes no connection of the space");
    }

    /// Sends the record `seq` of the writer `writer`.
    async fn send_record(&self, client: &mut Client, writer: u8, seq: u64) {
        let sealed = record(self.space, writer_id(writer), seq, 1, 5, RECORD_BYTES);
        assert_eq!(
            client.push(&sealed).await,
            RelayResponse::Pushed {
                outcomes: vec![RelayPushOutcome::Stored]
            }
        );
    }

    /// Stores [`RECORDS`] records and returns [`CONNECTIONS`] connections that wait for more.
    pub(crate) async fn store_and_wait(&self) -> Vec<Client> {
        let mut client = self.connect().await;
        for seq in 1..=RECORDS {
            self.send_record(&mut client, 4, seq).await;
        }
        drop(client);
        let mut waiting = Vec::new();
        for _ in 0..CONNECTIONS {
            let mut client = self.connect().await;
            let wait = RelayRequest::Wait {
                have: vec![SyncSeq {
                    writer: writer_id(4).to_hex(),
                    seq: RECORDS,
                }],
                authorization_after: 0,
                proposals_after: None,
            };
            write_frame(&mut client.stream, &wait).await.unwrap();
            waiting.push(client);
        }
        waiting
    }

    /// Sends records over [`CONNECTIONS`] connections as `load` says, until it stops.
    pub(crate) async fn keep_sending(self: Arc<Self>, load: Arc<Load>) {
        let mut senders = tokio::task::JoinSet::new();
        for index in 0..CONNECTIONS {
            let (served, load) = (Arc::clone(&self), Arc::clone(&load));
            // One after another, because the server takes few unproven connections of a source.
            let mut client = served.connect().await;
            senders.spawn(async move {
                let writer = 10 + u8::try_from(index).unwrap();
                let mut seq = 0;
                loop {
                    match load.pace() {
                        Pace::Stopped => return,
                        Pace::Quiet => tokio::time::sleep(QUIET_POLL).await,
                        Pace::Every(pause) => {
                            seq += 1;
                            served.send_record(&mut client, writer, seq).await;
                            load.sent.fetch_add(1, Ordering::Relaxed);
                            tokio::time::sleep(pause).await;
                        }
                    }
                }
            });
        }
        while let Some(ended) = senders.join_next().await {
            ended.unwrap();
        }
    }
}

/// How often a quiet sender looks for a new pace.
const QUIET_POLL: Duration = Duration::from_millis(5);
/// How often a refused connection is tried, longer in all than a wait takes.
const CONNECT_ATTEMPTS: usize = 60;
const CONNECT_PAUSE: Duration = Duration::from_secs(1);

/// What each connection of a [`Load`] does.
#[derive(Clone, Copy)]
pub(crate) enum Pace {
    Quiet,
    /// Sends one record, then waits this long.
    Every(Duration),
    Stopped,
}

/// The pace of the senders, changed while they run, and how much they sent.
pub(crate) struct Load {
    pace: Mutex<Pace>,
    pub(crate) sent: AtomicU64,
}

impl Load {
    pub(crate) fn quiet() -> Arc<Self> {
        Arc::new(Self {
            pace: Mutex::new(Pace::Quiet),
            sent: AtomicU64::new(0),
        })
    }

    pub(crate) fn set(&self, pace: Pace) {
        *self.pace.lock().unwrap() = pace;
    }

    fn pace(&self) -> Pace {
        *self.pace.lock().unwrap()
    }
}

#[tokio::test]
#[ignore = "needs a built server binary"]
async fn relay_process_memory_is_recorded() {
    let dir = TempDir::new();
    let process = ServerProcess::start("relay", dir.path()).await;
    tokio::time::sleep(SETTLE).await;
    println!("relay, empty: {}", process.describe());

    let identity = RelayIdentity::load_or_create(dir.path()).unwrap();
    let store = open_store(&dir, RetentionPolicy::default()).await;
    let code = setup::issue(
        &store,
        &identity,
        vec![process.endpoint.clone()],
        unix_time_ms(),
    )
    .await
    .unwrap();
    store.close().await;
    let address = process.endpoint.parse().unwrap();
    let served = ServedSpace::new(address, identity.fingerprint());
    let mut client = Client::connect_to(address, &served.fingerprint).await;
    client.hello(served.space).await;
    assert_eq!(
        client
            .claim(served.space, &code.code.token, &served.key, &admin())
            .await,
        RelayResponse::Claimed { epoch: 1 }
    );
    drop(client);
    let _waiting = served.store_and_wait().await;
    tokio::time::sleep(SETTLE).await;
    println!(
        "relay, {RECORDS} records and {CONNECTIONS} waiting connections: {}",
        process.describe()
    );
}
