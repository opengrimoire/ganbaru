//! The memory of an anchor process and the time a device takes to sync with it, recorded and
//! never asserted:
//! `GANBARU_SERVER_BINARY=<release binary> cargo test --release -p ganbaru-server --lib footprint -- --ignored --nocapture --test-threads=1`.

use super::*;
use crate::tests::process::ServerProcess;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_replica::anchor_link::ServerTransport;
use ganbaru_sync_replica::client::{ClientSession, Exchange, MAX_EXCHANGE_BYTES, PeerIds};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// How long the process settles before each reading.
const SETTLE: Duration = Duration::from_secs(10);
/// Measured exchanges of each kind; the median is reported.
const ROUNDS: usize = 21;
/// Projects each active exchange sends.
pub(super) const PROJECTS: usize = 50;

pub(super) fn median(mut runs: Vec<Duration>) -> Duration {
    runs.sort();
    runs[runs.len() / 2]
}

/// Exchanges the founder's personal space with the server through `transport`, as `device_id`.
pub(super) async fn exchange(
    founder: &Founder,
    transport: &ServerTransport,
    device_id: &str,
) -> usize {
    let engine = Engine::vault();
    let result = ClientSession {
        transport,
        ids: &PeerIds {
            vault_id: VAULT_ID.to_string(),
            space_id: founder.ctx.space.to_hex(),
            device_id: device_id.to_string(),
        },
        engine: &engine,
        pool: &founder.pool,
        ctx: &founder.ctx,
        writer: None,
        own_writers: &BTreeSet::new(),
        quarantined: &BTreeSet::new(),
        pull_skips: None,
        max_bytes: MAX_EXCHANGE_BYTES,
        listening: &[],
        records: None,
        build: None,
    }
    .exchange()
    .await
    .unwrap();
    let Exchange::Done(done) = result else {
        panic!("the exchange found a fork");
    };
    assert_eq!(done.problem, None);
    done.pushed
}

#[test]
#[ignore = "needs a built server binary"]
fn anchor_process_memory_and_sync_time_are_recorded() {
    block_on(async {
        let founder = Founder::new().await;
        let data = TempDir::new();
        let root = data.path();
        let process = ServerProcess::start("anchor", root).await;
        tokio::time::sleep(SETTLE).await;
        println!("anchor, no vault: {}", process.describe());

        let code = printed_code(root, &process.endpoint);
        enroll_server(&founder, &code).await;
        let device = TempDir::new();
        let manager = PairingManager::default();
        let device_id = manager.initialize(device.path().to_path_buf()).unwrap();
        let certificate = manager.certificate().unwrap();
        founder
            .sequence(
                &founder.admin,
                Entry::Enroll(Enroll {
                    device_id: device_id.clone(),
                    device_key: DeviceKeyPair::from_seed(&[31; 32]).unwrap().public_key(),
                    tls_fingerprint: Sha256::digest(certificate.as_ref()).into(),
                    label: "Laptop".to_string(),
                    device_kind: DeviceKind::Desktop,
                    role: DeviceRole::Member,
                }),
            )
            .await;
        upload(&founder, &code).await.unwrap();
        tokio::time::sleep(SETTLE).await;
        println!("anchor, idle with a small vault: {}", process.describe());

        let transport = ServerTransport {
            manager,
            target: setup_target(&code),
            loopback: LoopbackPolicy::Allow,
        };
        exchange(&founder, &transport, &device_id).await;
        let (mut idle, mut active, mut pushed) = (Vec::new(), Vec::new(), 0);
        for round in 0..ROUNDS {
            let started = Instant::now();
            exchange(&founder, &transport, &device_id).await;
            idle.push(started.elapsed());
            for index in 0..PROJECTS {
                founder
                    .add_project(&format!("project-{round}-{index}"))
                    .await;
            }
            let started = Instant::now();
            pushed = exchange(&founder, &transport, &device_id).await;
            active.push(started.elapsed());
            assert!(pushed >= PROJECTS, "{pushed} operations sent");
        }
        println!(
            "sync with the anchor: nothing to move median {:?} of {idle:?}; {pushed} operations \
             median {:?} of {active:?}",
            median(idle.clone()),
            median(active.clone()),
        );
        println!("anchor, after the exchanges: {}", process.describe());
    });
}
