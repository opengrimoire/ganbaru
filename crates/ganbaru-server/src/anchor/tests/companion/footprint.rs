//! The memory of a confined companion, and the time a device takes to sync with the server while
//! other people keep that companion busy, recorded and never asserted. The command is the one of
//! the measurements of a server without a companion.

use super::super::footprint::{PROJECTS, median};
use super::*;
use crate::config::DATABASE_FILE;
use crate::tests::process::{ServerProcess, children_of, memory_of};
use crate::tests::tls::footprint::{CONNECTIONS, Load, Pace, RECORDS, ServedSpace};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// How long the processes settle before each reading.
const SETTLE: Duration = Duration::from_secs(10);
/// How long the senders work, or rest, before an exchange is measured.
const LEAD: Duration = Duration::from_millis(300);
/// Measured exchanges of each kind; the median is reported.
const ROUNDS: usize = 21;
/// Ten people who each send something ten times a second, far more than people who edit do.
const BUSY: Pace = Pace::Every(Duration::from_millis(100));
/// Every connection sends the next record as soon as the last one is stored.
const FLAT_OUT: Pace = Pace::Every(Duration::ZERO);

#[test]
#[ignore = "needs a built server binary"]
fn companion_memory_and_sync_time_beside_it_are_recorded() {
    let vault = Vault::new();
    block_on(async {
        let listen = free_address();
        let options = ["--companion-listen", &listen.to_string()];
        let process = ServerProcess::start_with("anchor", vault.data.path(), &options).await;
        let transport = ServerTransport {
            manager: vault.manager.clone(),
            target: setup_target(&printed_code(vault.data.path(), &process.endpoint)),
            loopback: LoopbackPolicy::Allow,
        };
        tokio::time::sleep(SETTLE).await;
        println!("full copy, companion off: {}", process.describe());

        vault.ask(&transport, vault.role(true)).await;
        let address = PublicAddress {
            host: "127.0.0.1".to_string(),
            port: None,
        };
        let offer = turn_on(&vault, &transport, &address).await.unwrap();
        let certificate = offer.server.companion.unwrap().certificate_fingerprint;
        vault.name(&transport, Some(certificate)).await;
        tokio::time::sleep(SETTLE).await;
        let [companion] = children_of(process.pid())[..] else {
            panic!("the server runs one companion");
        };
        println!("full copy, companion on: {}", process.describe());
        println!("companion, idle: {}", memory_of(companion));

        let served = ServedSpace::claimed_for(
            listen,
            fingerprint_hex(&certificate),
            &vault.folder().join(DATABASE_FILE),
            vault.founder.ctx.space,
            vault.founder.admin.public_key(),
        )
        .await;
        let waiting = served.store_and_wait().await;
        tokio::time::sleep(SETTLE).await;
        println!(
            "companion, {RECORDS} records and {CONNECTIONS} waiting connections: {}",
            memory_of(companion)
        );
        drop(waiting);

        // The senders get a thread of their own, so they take no time from the measured device.
        let load = Load::quiet();
        let senders = std::thread::spawn({
            let load = Arc::clone(&load);
            move || block_on(Arc::new(served).keep_sending(load))
        });
        let paces = [
            ("quiet", Pace::Quiet),
            ("busy", BUSY),
            ("flat out", FLAT_OUT),
        ];
        let mut runs = [(); 3].map(|()| (Vec::new(), Vec::new(), 0, Duration::ZERO));
        exchange(&vault.founder, &transport, &vault.device_id).await;
        load.set(BUSY);
        while load.sent.load(Ordering::Relaxed) < CONNECTIONS as u64 {
            assert!(!senders.is_finished(), "the senders ended");
            tokio::time::sleep(LEAD).await;
        }
        for round in 0..ROUNDS {
            // The kinds take turns, so a change of the machine meanwhile touches all of them.
            for ((kind, pace), (idle, active, sent, time)) in paces.iter().zip(&mut runs) {
                load.set(*pace);
                tokio::time::sleep(LEAD).await;
                let (before, since) = (load.sent.load(Ordering::Relaxed), Instant::now());
                let started = Instant::now();
                exchange(&vault.founder, &transport, &vault.device_id).await;
                idle.push(started.elapsed());
                for index in 0..PROJECTS {
                    let id = format!("project-{kind}-{round}-{index}");
                    vault.founder.add_project(&id).await;
                }
                let started = Instant::now();
                let pushed = exchange(&vault.founder, &transport, &vault.device_id).await;
                active.push(started.elapsed());
                assert!(pushed >= PROJECTS, "{pushed} operations sent");
                assert!(!senders.is_finished(), "the senders ended");
                *sent += load.sent.load(Ordering::Relaxed) - before;
                *time += since.elapsed();
            }
        }
        for ((kind, _), (idle, active, sent, time)) in paces.iter().zip(runs) {
            println!(
                "sync beside a {kind} companion: nothing to move median {:?} of {idle:?}; \
                 {PROJECTS} projects median {:?} of {active:?}; {:.0} records a second",
                median(idle.clone()),
                median(active.clone()),
                sent as f64 / time.as_secs_f64(),
            );
        }
        println!("companion, after the load: {}", memory_of(companion));
        load.set(Pace::Stopped);
        senders.join().unwrap();
    });
}
