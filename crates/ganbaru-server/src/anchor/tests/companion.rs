//! An anchor beside a companion that behaves badly, while a device of the vault syncs. The
//! companions are shell scripts, because the server binary cannot misbehave on request.

use super::footprint::exchange;
use super::*;
use crate::anchor::companion::Launch;
use crate::companion::control::{FromCompanion, Message, ToCompanion, VaultClaimant};
use crate::tests::free_address;
use ganbaru_sync_contracts::authorization::{
    Companion, Remove, Server, ServerConfig, ServerMode, SetRole,
};
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::anchor::{CompanionOutcome, CompanionReason, NOT_ADMIN_CODE};
use ganbaru_sync_network::protocol::{ControlMessage, PROTOCOL_VERSION};
use ganbaru_sync_replica::anchor_link::{ServerTransport, dial_server, request_on};
use ganbaru_sync_replica::client::{PeerIds, SyncTransport, propose};
use ganbaru_sync_replica::companion_setup::{
    CompanionOffer, CompanionSetupError, PublicAddress, try_companion,
};
use ganbaru_sync_replica::peers::admission::fingerprint_hex;
use ganbaru_sync_replica::serve::server::AUTHENTICATION_REQUIRED_CODE;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::net::SocketAddr;

mod footprint;

const FINGERPRINT: [u8; 32] = [7; 32];
const SECOND_ADMIN: &str = JOINED;
/// Longest an exchange may take while a companion misbehaves.
const EXCHANGE_LIMIT: Duration = Duration::from_secs(5);
/// Callers at the open port in each round, more than its queue holds.
const STRANGERS: usize = 150;
/// Holds the port, keeps every message of the server, and ends with it.
const LISTEN_ONLY: &str = "exec cat 3<&0 <&1 > heard";

/// The companion of a test that never names one.
pub(super) fn never() -> Launch {
    script(SocketAddr::from(([127, 0, 0, 1], 1)), "exit 1")
}

fn script(listen: SocketAddr, script: &str) -> Launch {
    Launch {
        listen,
        program: PathBuf::from("/bin/sh"),
        arguments: vec!["-c".to_string(), script.to_string()],
    }
}

fn say(message: FromCompanion) -> String {
    let octal: String = message
        .encode()
        .iter()
        .map(|byte| format!("\\{byte:03o}"))
        .collect();
    format!("printf '{octal}'\n")
}

/// Notes the start and its process id, reports an honest start, and goes on with `then`.
fn starts_and(then: &str) -> String {
    let confined = say(FromCompanion::Confined);
    let ready = say(FromCompanion::Ready {
        fingerprint: FINGERPRINT,
    });
    format!("echo $$ >> starts\n{confined}{ready}{then}\n")
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long until {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A server with the founder's vault in `data`, and a device of that vault.
struct Vault {
    data: TempDir,
    founder: Founder,
    server: Enroll,
    second_admin: AdminKeyPair,
    manager: PairingManager,
    device_id: String,
    /// Requests asked so far. Each one is made a millisecond later, because the anchor answers
    /// an equal request with the entry it already has.
    asked: Cell<u64>,
    _device: TempDir,
}

impl Vault {
    /// The vault on a server that has the anchor already. That server ran in a runtime of its
    /// own, so nothing of it still has the database open.
    fn new() -> Self {
        block_on(Self::enrolled())
    }

    async fn enrolled() -> Self {
        let founder = Founder::new().await;
        let data = TempDir::new();
        let root = data.path().to_path_buf();
        let device = TempDir::new();
        let manager = PairingManager::default();
        let device_id = manager.initialize(device.path().to_path_buf()).unwrap();
        let certificate = manager.certificate().unwrap();
        let second_admin = AdminKeyPair::from_seed(&[61; 32]).unwrap();
        let entries = [
            Enroll {
                device_id: device_id.clone(),
                device_key: DeviceKeyPair::from_seed(&[31; 32]).unwrap().public_key(),
                tls_fingerprint: Sha256::digest(certificate.as_ref()).into(),
                label: "Laptop".to_string(),
                device_kind: DeviceKind::Desktop,
                role: DeviceRole::Member,
            },
            Enroll {
                device_id: SECOND_ADMIN.to_string(),
                device_key: DeviceKeyPair::from_seed(&[50; 32]).unwrap().public_key(),
                tls_fingerprint: [52; 32],
                label: "Work desktop".to_string(),
                device_kind: DeviceKind::Desktop,
                role: DeviceRole::Admin(second_admin.public_key()),
            },
        ];
        for entry in entries {
            founder.sequence(&founder.admin, Entry::Enroll(entry)).await;
        }
        let (vault, folder) = (&founder, &root);
        let server = with_anchor(folder, |endpoint| async move {
            let code = printed_code(folder, &endpoint);
            let server = server_enrollment(vault, &code).await;
            upload(vault, &code).await.unwrap();
            wait_for_anchor(folder, &server.device_id).await;
            server
        })
        .await;
        Self {
            data,
            founder,
            server,
            second_admin,
            manager,
            device_id,
            asked: Cell::new(0),
            _device: device,
        }
    }

    fn folder(&self) -> PathBuf {
        DataPaths::new(self.data.path().to_path_buf()).companion()
    }

    /// The process ids of every start so far.
    fn starts(&self) -> Vec<String> {
        let starts = std::fs::read_to_string(self.folder().join("starts")).unwrap_or_default();
        starts.lines().map(str::to_string).collect()
    }

    /// Runs `scenario` against the server with the companion `launch`, then stops the server
    /// with all its tasks.
    fn serve<F: Future<Output = ()>>(
        &self,
        launch: Launch,
        scenario: impl FnOnce(ServerTransport) -> F,
    ) {
        block_on(self.served(launch, scenario));
    }

    async fn served<F: Future<Output = ()>>(
        &self,
        launch: Launch,
        scenario: impl FnOnce(ServerTransport) -> F,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = listener.local_addr().unwrap().to_string();
        let (stop, shutdown) = oneshot::channel();
        let options = crate::anchor::ServeOptions {
            limits: crate::limits::anchor_connection_limits(),
            policy: crate::limits::anchor_pre_auth_policy(),
            companion: launch,
        };
        let target = setup_target(&printed_code(self.data.path(), &endpoint));
        let scenario = async {
            scenario(ServerTransport {
                manager: self.manager.clone(),
                target,
                loopback: LoopbackPolicy::Allow,
            })
            .await;
            stop.send(()).unwrap();
        };
        let server = crate::anchor::serve_with(listener, self.data.path(), shutdown, options);
        let (served, ()) = tokio::join!(server, scenario);
        served.unwrap();
    }

    /// Makes the connecting device an admin, or a member again.
    fn role(&self, admin: bool) -> Entry {
        let key = AdminKeyPair::from_seed(&[62; 32]).unwrap().public_key();
        Entry::SetRole(SetRole::Device {
            device_id: self.device_id.clone(),
            role: if admin {
                DeviceRole::Admin(key)
            } else {
                DeviceRole::Member
            },
        })
    }

    /// Asks the anchor for `entry`, signed by the founder's admin key.
    async fn ask(&self, transport: &ServerTransport, entry: Entry) {
        let charter = {
            let mut conn = self.founder.pool.acquire().await.unwrap();
            charter_hash(&Engine::vault(), &mut conn, &self.founder.ctx)
                .await
                .unwrap()
        };
        let space = self.founder.ctx.space;
        self.asked.set(self.asked.get() + 1);
        let now = NOW_MS + self.asked.get();
        let proposal = authority::propose(space, charter, &self.founder.admin, entry, now).unwrap();
        let ids = PeerIds {
            vault_id: VAULT_ID.to_string(),
            space_id: space.to_hex(),
            device_id: self.device_id.clone(),
        };
        propose(transport, &ids, &proposal).await.unwrap().unwrap();
    }

    /// Makes the log name this server, with the companion `companion` beside it.
    async fn name(&self, transport: &ServerTransport, companion: Option<[u8; 32]>) {
        let companion = companion.map(|certificate_fingerprint| Companion {
            endpoints: vec!["share.example.org:43824".to_string()],
            certificate_fingerprint,
            port: 43824,
        });
        let server = Server {
            mode: ServerMode::Anchor,
            endpoints: vec!["server.example.org:43823".to_string()],
            certificate_fingerprint: self.server.tls_fingerprint,
            companion,
        };
        let entry = Entry::ServerConfig(ServerConfig {
            server: Some(server),
        });
        self.ask(transport, entry).await;
    }

    /// Whether the last thing the companion heard is that `admins` may claim.
    fn heard_last(&self, admins: &[&AdminKeyPair]) -> bool {
        let mut keys: BTreeSet<_> = admins.iter().map(|admin| admin.public_key()).collect();
        let DeviceRole::Admin(server) = self.server.role else {
            panic!("the server is an admin");
        };
        keys.insert(server);
        let claimant = VaultClaimant::within_limit(self.founder.ctx.space, keys);
        let heard = std::fs::read(self.folder().join("heard")).unwrap_or_default();
        heard.ends_with(&ToCompanion::Claimant(claimant).encode())
    }
}

/// Asks the anchor to run its companion on trial.
async fn start_trial(transport: &ServerTransport) -> Result<ControlMessage, String> {
    let request = ControlMessage::AnchorCompanionStart {
        protocol_version: PROTOCOL_VERSION,
    };
    transport.request(request).await
}

fn refusal_code(answer: ControlMessage) -> String {
    let ControlMessage::Error { code, .. } = answer else {
        panic!("answered {answer:?}");
    };
    code
}

fn is_alive(pid: &str) -> bool {
    Path::new("/proc").join(pid).exists()
}

#[test]
fn the_companion_runs_while_the_log_names_it_and_hears_who_may_claim() {
    let vault = Vault::new();
    let listen = free_address();
    let launch = || script(listen, &starts_and(LISTEN_ONLY));
    let is_open = || std::net::TcpStream::connect(listen).is_ok();
    let founder = &vault.founder.admin;
    vault.serve(launch(), |transport| {
        let vault = &vault;
        async move {
            exchange(&vault.founder, &transport, &vault.device_id).await;
            vault.name(&transport, None).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(!vault.folder().exists(), "nobody turned it on");
            assert!(!is_open());

            vault.name(&transport, Some(FINGERPRINT)).await;
            until("both admins may claim", || {
                vault.heard_last(&[founder, &vault.second_admin])
            })
            .await;
            assert!(is_open());

            let removed = Entry::Remove(Remove {
                device_id: SECOND_ADMIN.to_string(),
            });
            vault.ask(&transport, removed).await;
            until("the removed admin lost the right", || {
                vault.heard_last(&[founder])
            })
            .await;
            assert_eq!(vault.starts().len(), 1, "it went on running");
        }
    });
    assert!(!is_alive(&vault.starts()[0]), "it ends with the server");
    assert!(!is_open());

    vault.serve(launch(), |transport| {
        let vault = &vault;
        async move {
            // Nothing but the log says that it should run.
            until("it runs again", || {
                vault.starts().len() == 2 && vault.heard_last(&[founder])
            })
            .await;
            vault.name(&transport, None).await;
            until("it ended", || !is_alive(&vault.starts()[1])).await;
            until("its port closed", || !is_open()).await;
        }
    });
}

#[test]
fn a_companion_named_beside_another_server_does_not_run() {
    let mut vault = Vault::new();
    vault.server.tls_fingerprint = [5; 32];
    let launch = script(free_address(), &starts_and(LISTEN_ONLY));
    vault.serve(launch, |transport| {
        let vault = &vault;
        async move {
            vault.name(&transport, Some(FINGERPRINT)).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(!vault.folder().exists());
        }
    });
}

#[test]
fn a_device_syncs_whatever_the_companion_does() {
    let misbehaviors = [
        ("it dies at once", "echo $$ >> starts; exit 1".to_string()),
        ("it dies after it served", starts_and("exit 1")),
        ("it kills itself", starts_and("kill -9 $$")),
        (
            "it floods its errors and fills its folder",
            starts_and("i=0; while :; do echo no >&2; : > file$i; i=$((i + 1)); done"),
        ),
        (
            "it talks out of turn",
            starts_and(&format!(
                "while :; do {} done",
                say(FromCompanion::Confined)
            )),
        ),
        ("it takes no connection", starts_and(LISTEN_ONLY)),
    ];
    let vault = Vault::new();
    let listen = free_address();
    vault.serve(script(listen, "exit 1"), |transport| {
        let vault = &vault;
        async move { vault.name(&transport, Some(FINGERPRINT)).await }
    });
    for (index, (what, misbehavior)) in misbehaviors.iter().enumerate() {
        let before = vault.starts();
        vault.serve(script(listen, misbehavior), |transport| {
            let vault = &vault;
            async move {
                until("the companion started", || {
                    vault.starts().last() != before.last()
                })
                .await;
                let mut callers = Vec::new();
                for round in 0..3 {
                    for _ in 0..STRANGERS {
                        callers.extend(
                            tokio::time::timeout(
                                Duration::from_millis(5),
                                TcpStream::connect(listen),
                            )
                            .await,
                        );
                    }
                    let project = format!("project-{index}-{round}");
                    vault.founder.add_project(&project).await;
                    let exchange = exchange(&vault.founder, &transport, &vault.device_id);
                    let pushed = tokio::time::timeout(EXCHANGE_LIMIT, exchange)
                        .await
                        .unwrap_or_else(|_| panic!("the device waited while {what}"));
                    assert!(pushed > 0, "the device sent nothing while {what}");
                }
            }
        });
        for pid in vault.starts() {
            assert!(!is_alive(&pid), "a process is left after {what}");
        }
    }
}

#[test]
fn only_an_admin_device_starts_a_trial() {
    let vault = Vault::new();
    let listen = free_address();
    let launch = || script(listen, &starts_and(LISTEN_ONLY));
    vault.serve(launch(), |transport| {
        let vault = &vault;
        async move {
            let member = start_trial(&transport).await.unwrap();
            assert_eq!(refusal_code(member), NOT_ADMIN_CODE);

            let mut bare = dial_server(&transport.target, None, transport.loopback)
                .await
                .unwrap();
            let request = ControlMessage::AnchorCompanionStart {
                protocol_version: PROTOCOL_VERSION,
            };
            let bare = request_on(&mut bare, &request).await.unwrap();
            assert_eq!(refusal_code(bare), AUTHENTICATION_REQUIRED_CODE);

            let elsewhere = TempDir::new();
            let stranger = PairingManager::default();
            stranger.initialize(elsewhere.path().to_path_buf()).unwrap();
            let stranger = ServerTransport {
                manager: stranger,
                ..transport.clone()
            };
            start_trial(&stranger)
                .await
                .expect_err("a device the vault does not know has no connection");
            assert!(!vault.folder().exists(), "nobody turned it on");

            vault.ask(&transport, vault.role(true)).await;
            let started = ControlMessage::AnchorCompanion {
                outcome: CompanionOutcome::Serves {
                    port: listen.port(),
                    certificate_fingerprint: fingerprint_hex(&FINGERPRINT),
                },
            };
            assert_eq!(start_trial(&transport).await.unwrap(), started);
            assert_eq!(start_trial(&transport).await.unwrap(), started);
            assert_eq!(vault.starts().len(), 1, "it runs once");

            vault.ask(&transport, vault.role(false)).await;
            let demoted = start_trial(&transport).await.unwrap();
            assert_eq!(refusal_code(demoted), NOT_ADMIN_CODE);

            vault.ask(&transport, vault.role(true)).await;
            let removed = Entry::Remove(Remove {
                device_id: vault.device_id.clone(),
            });
            vault.ask(&transport, removed).await;
            let removed = start_trial(&transport).await;
            if let Ok(answer) = removed {
                assert_ne!(refusal_code(answer), NOT_ADMIN_CODE);
            }
        }
    });
    // The log never named it, so the server does not start it again.
    vault.serve(launch(), |_| async {
        tokio::time::sleep(Duration::from_millis(500)).await;
    });
    assert_eq!(vault.starts().len(), 1);
}

#[test]
fn a_trial_that_cannot_run_answers_with_the_reason() {
    let vault = Vault::new();
    let taken = std::net::TcpListener::bind(free_address()).unwrap();
    let listen = taken.local_addr().unwrap();
    let companion = script(listen, &starts_and(LISTEN_ONLY));
    vault.serve(companion, |transport| {
        let vault = &vault;
        async move {
            vault.ask(&transport, vault.role(true)).await;
            let refused = ControlMessage::AnchorCompanion {
                outcome: CompanionOutcome::Refused {
                    reason: CompanionReason::PortTaken,
                },
            };
            assert_eq!(start_trial(&transport).await.unwrap(), refused);
        }
    });
}

#[test]
fn a_device_turns_the_companion_on_only_at_an_address_that_leads_to_it() {
    let vault = Vault::new();
    let listen = free_address();
    let launch = script(listen, &starts_and(LISTEN_ONLY));
    vault.serve(launch, |transport| {
        let vault = &vault;
        async move {
            // The full copy has the address, with its own certificate.
            let anchor: SocketAddr = transport.target.endpoints[0].parse().unwrap();
            let address = PublicAddress {
                host: "127.0.0.1".to_string(),
                port: Some(anchor.port()),
            };
            let refused = turn_on(vault, &transport, &address).await;
            assert_eq!(refused, Err(CompanionSetupError::NotAdmin));
            assert!(!vault.folder().exists(), "nobody turned it on");

            vault.ask(&transport, vault.role(true)).await;
            let other = turn_on(vault, &transport, &address).await;
            assert!(
                matches!(other, Err(CompanionSetupError::AddressOfAnother(_))),
                "{other:?}"
            );
            assert_eq!(vault.starts().len(), 1, "the trial goes on by itself");
        }
    });
    vault.serve(script(listen, &starts_and(LISTEN_ONLY)), |_| async {
        tokio::time::sleep(Duration::from_millis(500)).await;
    });
    assert_eq!(vault.starts().len(), 1, "a failed check turns nothing on");
}

/// The confined companion of the built server, turned on, restarted, turned off, and on again.
#[test]
#[ignore = "needs a built server binary"]
fn the_built_companion_keeps_its_certificate() {
    let vault = Vault::new();
    let listen = free_address();
    let launch = || Launch {
        listen,
        program: crate::tests::process::binary(),
        arguments: vec![crate::companion::COMMAND.to_string()],
    };
    let is_open = || std::net::TcpStream::connect(listen).is_ok();
    let address = PublicAddress {
        host: "127.0.0.1".to_string(),
        port: None,
    };
    let certificate = Cell::new(None);
    vault.serve(launch(), |transport| {
        let (vault, address, certificate) = (&vault, &address, &certificate);
        async move {
            vault.ask(&transport, vault.role(true)).await;
            let offer = turn_on(vault, &transport, address).await.unwrap();
            assert!(offer.address_answered);
            let companion = offer.server.companion.unwrap();
            assert_eq!(companion.port, listen.port());
            assert_eq!(companion.endpoints, [listen.to_string()]);
            certificate.set(Some(companion.certificate_fingerprint));
            vault
                .name(&transport, Some(companion.certificate_fingerprint))
                .await;
        }
    });
    assert!(!is_open(), "it ends with the server");
    vault.serve(launch(), |transport| {
        let (vault, address, certificate) = (&vault, &address, &certificate);
        async move {
            until("it runs again", is_open).await;
            vault.name(&transport, None).await;
            until("it ended", || !is_open()).await;
            let offer = turn_on(vault, &transport, address).await.unwrap();
            let again = offer.server.companion.unwrap().certificate_fingerprint;
            assert_eq!(Some(again), certificate.get(), "it is the same server");
        }
    });
}

/// Turns the companion on at `address`, up to the entry in the log.
async fn turn_on(
    vault: &Vault,
    transport: &ServerTransport,
    address: &PublicAddress,
) -> Result<CompanionOffer, CompanionSetupError> {
    let named = Server {
        mode: ServerMode::Anchor,
        endpoints: transport.target.endpoints.clone(),
        certificate_fingerprint: transport.target.certificate_fingerprint,
        companion: None,
    };
    try_companion(&vault.manager, &named, address, transport.loopback).await
}
