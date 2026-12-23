//! The same share beside a real full copy: the built server runs as its own process with its
//! confined companion, takes over as the main device of Alice's vault, and delivers for her.

use super::*;
use crate::anchor_link::{ServerTarget, ServerTransport, local_compatibility};
use crate::anchor_setup::open_setup;
use crate::backup::{ArchiveGate, VAULT_MANIFEST_FILE, create_snapshot_archive};
use crate::client::SyncTransport;
use crate::companion_setup::{PublicAddress, try_companion};
use crate::service::AuthorityAction;
use ganbaru_server::config::AnchorSetupConfig;
use ganbaru_sync_network::pairing::PinnedCharter;
use ganbaru_sync_network::protocol::anchor::AnchorSetupCode;
use ganbaru_sync_network::protocol::{BundleMetadata, encode_sync_charter, sha256_file};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// Environment variable that names the server binary to run.
const BINARY_VARIABLE: &str = "GANBARU_SERVER_BINARY";
const APP_VERSION: &str = "0.0.0-test";
/// How often and how many times a test looks for something the server does on its own.
const POLL: Duration = Duration::from_millis(250);
const POLLS: usize = 80;

/// A full copy in its own process and folder, both gone on drop.
struct FullCopy {
    child: Child,
    data_dir: PathBuf,
    /// Where its companion listens.
    companion: String,
    code: AnchorSetupCode,
}

impl FullCopy {
    /// Starts the built server with a setup code for one vault.
    async fn start() -> Self {
        let binary = std::env::var_os(BINARY_VARIABLE)
            .unwrap_or_else(|| panic!("set {BINARY_VARIABLE} to a built ganbaru-server"));
        let data_dir =
            std::env::temp_dir().join(format!("ganbaru-full-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let [listen, companion] = free_addresses();
        let text = ganbaru_server::anchor::setup(&AnchorSetupConfig {
            data_dir: data_dir.clone(),
            endpoints: vec![listen.clone()],
        })
        .expect("print a setup code");
        let code = text
            .lines()
            .find_map(|line| line.strip_prefix("Setup code: "))
            .expect("a setup code");
        let child = Command::new(binary)
            .args(["anchor", "--listen", &listen])
            .args(["--companion-listen", &companion])
            .arg("--data-dir")
            .arg(&data_dir)
            .stdin(Stdio::null())
            .spawn()
            .expect("start the server");
        let server = Self {
            child,
            data_dir,
            companion,
            code: AnchorSetupCode::from_text(code).expect("read the setup code"),
        };
        until("the server listening", || async {
            tokio::net::TcpStream::connect(&listen).await.is_ok()
        })
        .await;
        server
    }

    /// Rows of `table` with `id` in the vault the server holds.
    async fn count(&self, table: &'static str, id: &str) -> i64 {
        let database = self
            .data_dir
            .join("vault")
            .join(crate::backup::DATABASE_FILE);
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(database)
            .read_only(true);
        let pool = SqlitePool::connect_with(options)
            .await
            .expect("open the vault of the server");
        let count = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM {table} WHERE id = ?"
        )))
        .bind(id)
        .fetch_one(&pool)
        .await
        .expect("count the rows");
        pool.close().await;
        count
    }
}

impl Drop for FullCopy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

/// Two loopback addresses no socket holds at the time of the call.
fn free_addresses() -> [String; 2] {
    [(); 2]
        .map(|()| std::net::TcpListener::bind("127.0.0.1:0").expect("bind a port"))
        .map(|listener| listener.local_addr().expect("local address").to_string())
}

async fn until<F, Fut>(what: &str, done: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..POLLS {
        if done().await {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
    panic!("{what} never happened");
}

/// Runs passes of `device` until `done` holds.
async fn passes_until<F, Fut>(device: &Device, what: &str, done: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    until(what, || async {
        device.pass().await;
        done().await
    })
    .await;
}

/// Adds `server` to the vault of `alice` as Settings does, and hands it the vault, as the main
/// device when `takes_over`.
async fn add_full_copy(alice: &Person, server: &FullCopy, takes_over: bool) {
    let personal = SpaceId::personal(alice.vault_id);
    let open = || {
        open_setup(
            &server.code,
            APP_VERSION,
            Some(alice.vault_id),
            LoopbackPolicy::Allow,
        )
    };
    let enrollment = open()
        .await
        .expect("prove the setup code")
        .identity()
        .enrollment
        .clone();
    let device = &alice.device;
    let asked = device
        .runtime
        .request_authority(AuthorityAction::EnrollServer(enrollment.clone()))
        .expect("ask for the enrollment");
    device.pass().await;
    asked
        .await
        .expect("the pass answered")
        .expect("enroll the server");
    passes_until(device, "the server in the log", || async {
        alice.view(personal).await.server.is_some()
    })
    .await;

    let mut conn = acquire(&device.pool).await.expect("connection");
    let charter = Engine::vault()
        .charter(&mut conn, &alice.ctx(personal))
        .await
        .expect("read the charter")
        .expect("the vault has a charter");
    drop(conn);
    let vault = device.host.vault();
    // The app writes the marker of a vault when it creates one; the test bench needs none.
    std::fs::write(
        vault.join(VAULT_MANIFEST_FILE),
        format!(
            r#"{{"app":"ganbaru","schemaVersion":1,"vaultId":"{}","displayName":"Alice","createdAt":"{TIMESTAMP}","hasData":true}}"#,
            alice.vault_id
        ),
    )
    .expect("write the vault marker");
    let staging = vault.with_file_name("upload");
    std::fs::create_dir_all(&staging).expect("create the staging folder");
    let archive = staging.join("snapshot.zip");
    create_snapshot_archive(
        &ArchiveGate::process(),
        &vault,
        &staging.join("snapshot.sqlite"),
        &archive,
    )
    .await
    .expect("archive the vault");
    open()
        .await
        .expect("prove the setup code again")
        .upload(
            bundle_metadata(alice, &archive),
            &archive,
            PinnedCharter {
                charter: encode_sync_charter(&charter),
                person_key: alice.key().public_key().to_text(),
            },
            takes_over,
        )
        .await
        .expect("upload the vault");
    if !takes_over {
        // It lets devices in only once it runs the vault.
        let transport = ServerTransport {
            manager: device.host.pairing(),
            target: ServerTarget::of(&alice.view(personal).await).expect("a full copy"),
            loopback: LoopbackPolicy::Allow,
        };
        let hello = ControlMessage::AnchorHello {
            protocol_version: protocol::PROTOCOL_VERSION,
            compatibility: local_compatibility(APP_VERSION),
            client_nonce: protocol::relay::encode_relay_bytes(
                &protocol::anchor::anchor_nonce().expect("a nonce"),
            ),
        };
        return until("the server running the vault", || async {
            transport.request(hello.clone()).await.is_ok()
        })
        .await;
    }
    passes_until(device, "the server becoming the main device", || async {
        alice.view(personal).await.anchor_device_id == enrollment.device_id
    })
    .await;
}

fn bundle_metadata(alice: &Person, archive: &Path) -> BundleMetadata {
    BundleMetadata {
        protocol_version: protocol::PROTOCOL_VERSION,
        compatibility: local_compatibility(APP_VERSION),
        vault_id: alice.vault_id.to_string(),
        device_id: alice.id().to_string(),
        transfer_id: "transfer-full-copy".to_string(),
        archive_bytes: archive.metadata().expect("archive size").len(),
        archive_sha256: sha256_file(archive).expect("archive digest"),
        derived_state_stale: false,
    }
}

/// Turns delivery to other people on at the address of `door`, as Contacts does, and returns
/// the relay the rest of the test shares through. Bob's mailbox stays on a relay of his own.
async fn turn_on(alice: &Person, server: &FullCopy) -> (TestRelay, Door) {
    let personal = SpaceId::personal(alice.vault_id);
    let mut relay = start_relay().await;
    relay.guests = Some(Box::new(start_relay().await));
    relay.target.endpoints = vec![server.companion.clone()];
    let door = Door::before(&mut relay).await;
    let named = alice
        .view(personal)
        .await
        .server
        .expect("the log names the server");
    let offer = try_companion(
        &alice.device.host.pairing(),
        &named,
        &PublicAddress {
            host: "127.0.0.1".to_string(),
            port: Some(door.address.port()),
        },
        LoopbackPolicy::Allow,
    )
    .await
    .expect("the server starts its companion");
    assert!(offer.address_answered);
    let companion = offer.server.companion.clone().expect("a companion");
    assert_eq!(companion.endpoints, relay.target.endpoints);
    relay.target.certificate_fingerprint = companion.certificate_fingerprint;
    relay.full_copy = Some(offer.server.clone());
    set_server(&alice.device, Some(offer.server)).await;
    passes_until(&alice.device, "the companion in the log", || async {
        alice.view(personal).await.server == relay.full_copy
    })
    .await;
    (relay, door)
}

/// A server Alice removes stops serving other people, although no device names or uses it anymore.
#[test]
#[ignore = "needs a built server binary"]
fn the_built_companion_stops_once_its_server_is_removed() {
    block_on(|| async {
        let network = Network::default();
        let inviter = Inviter::new(&network, &start_relay().await).await;
        let alice = &inviter.alice;
        let server = FullCopy::start().await;
        add_full_copy(alice, &server, false).await;
        let (_relay, _door) = turn_on(alice, &server).await;
        let serves = || async {
            tokio::net::TcpStream::connect(&server.companion)
                .await
                .is_ok()
        };
        assert!(serves().await);

        set_server(&alice.device, None).await;
        passes_until(&alice.device, "the companion stopping", || async {
            !serves().await
        })
        .await;
        let named = alice.view(SpaceId::personal(alice.vault_id)).await.server;
        assert_eq!(named, None);
    });
}

/// One project is shared before the server takes over and one right after it was created with
/// the server as the main device. Bob joins both, and the whole life of the first goes through
/// the companion, while the full copy gets what he wrote from Alice's desktop.
#[test]
#[ignore = "needs a built server binary"]
fn a_share_lives_beside_the_built_full_copy() {
    block_on(|| async {
        let network = Network::default();
        let mut inviter = Inviter::new(&network, &start_relay().await).await;
        let server = FullCopy::start().await;
        add_full_copy(&inviter.alice, &server, true).await;
        let (relay, door) = turn_on(&inviter.alice, &server).await;
        let alice = &inviter.alice;
        let personal = SpaceId::personal(alice.vault_id);
        assert!(alice.device.runtime.space_statuses().iter().all(|space| {
            assert_eq!(space.problem, None);
            true
        }));

        alice.device.add_project("later", 1).await;
        let asked = alice
            .device
            .runtime
            .request_shared_space(super::super::super::super::project_root("later"))
            .expect("request shared space");
        alice.device.pass().await;
        let later = asked
            .await
            .expect("founding answered")
            .expect("found the space");
        passes_until(&alice.device, "the new space", || async {
            holds(alice, later.charter.space).await
        })
        .await;
        for space in [inviter.space(), later.charter.space] {
            passes_until(&alice.device, "the relay of the space", || async {
                alice.view(space).await.server == Some(relay_server(&relay))
            })
            .await;
            assert_eq!(alice.view(space).await.anchor_device_id, alice.id());
        }
        assert_ne!(alice.view(personal).await.anchor_device_id, alice.id());

        inviter.alice.mailbox = Mailbox::create(&relay, ALICE_SEED, &inviter.alice.device).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let issued = join_with_folder(&inviter, &mut bob, &relay).await;
        let first = std::mem::replace(&mut inviter.charter, later);
        let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        assert_eq!(bob.device.count("projects", "later").await, 1);
        inviter.charter = first;

        network.set_offline(inviter.alice.id(), true);
        the_project_lives(&network, &door, &mut inviter, &mut bob, &issued).await;
        assert!(door.connections() > 0, "people come through the companion");
        let bob_wrote = ganbaru_sync_contracts::creator_key(
            "conversation-item",
            &bob.key().public_key().contact_id(),
            "bob-writes",
        )
        .expect("creator key");
        for (table, id) in [
            ("notes_pages", "page-bob"),
            ("chat_conversation_items", bob_wrote.as_str()),
        ] {
            assert_eq!(server.count(table, id).await, 1, "the full copy has {id}");
        }
    });
}
