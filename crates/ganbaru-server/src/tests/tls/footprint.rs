//! The memory of a relay process, recorded and never asserted:
//! `GANBARU_SERVER_BINARY=<release binary> cargo test -p ganbaru-server --lib footprint -- --ignored --nocapture --test-threads=1`.

use super::*;
use crate::identity::RelayIdentity;
use crate::setup;
use crate::tests::process::ServerProcess;

/// How long the process settles before each reading.
const SETTLE: Duration = Duration::from_secs(5);
/// Records stored before the readings, each of [`RECORD_BYTES`].
const RECORDS: u64 = 2_100;
const RECORD_BYTES: usize = 879;
/// Connections held in a wait.
const CONNECTIONS: usize = 10;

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
    let fingerprint = identity.fingerprint();
    let space = space_id(1);
    let key = access(&space, 1);
    let mut client = Client::connect_to(address, &fingerprint).await;
    client.hello(space).await;
    assert_eq!(
        client.claim(space, &code.code.token, &key, &admin()).await,
        RelayResponse::Claimed { epoch: 1 }
    );
    client.auth(space, 1, &key).await;
    for seq in 1..=RECORDS {
        let sealed = record(space, writer_id(4), seq, 1, 5, RECORD_BYTES);
        assert_eq!(
            client.push(&sealed).await,
            RelayResponse::Pushed {
                outcomes: vec![RelayPushOutcome::Stored]
            }
        );
    }
    drop(client);
    let mut waiting = Vec::new();
    for _ in 0..CONNECTIONS {
        let mut client = Client::connect_to(address, &fingerprint).await;
        client.hello(space).await;
        client.auth(space, 1, &key).await;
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
    tokio::time::sleep(SETTLE).await;
    println!(
        "relay, {RECORDS} records and {CONNECTIONS} waiting connections: {}",
        process.describe()
    );
}
