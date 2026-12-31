//! The member sync listener over real TLS: who completes a handshake and what it answers.

use super::super::fetch::{RetryWindow, fetch_bundle_within};
use super::*;
use crate::sync::hub::{OpenHubVault, SyncHub};
use crate::sync::lan::pairing::{PendingAcknowledgement, certificate_fingerprint};
use crate::sync::lan::protocol::decode_certificate_fingerprint;
use ganbaru_sync::{AuthorizationView, EnrolledDevice};
use ganbaru_sync_contracts::{AdminPublicKey, DeviceKind as SyncDeviceKind, DevicePublicKey};
use ganbaru_sync_replica::peers::admission::MemberAdmission;
use ganbaru_sync_replica::serve::live::{
    CHAT_LIVE_NOT_HERE_CODE, ChatApprovalAnswer, ChatLiveAnswer, ChatLivePage, ChatLiveReader,
    ChatLiveRoutes,
};

const VAULT: &str = "vault-1";

/// The id of the device whose certificate has `fingerprint`.
fn derived_id(fingerprint: &str) -> String {
    let digest = decode_certificate_fingerprint(fingerprint).expect("fingerprint");
    ganbaru_sync_contracts::device_id_for_fingerprint(&digest).expect("device id")
}

/// Admission the test changes while the listener runs, as a log update or a quarantine does.
type SharedAdmission = std::sync::Arc<std::sync::Mutex<Option<MemberAdmission>>>;

/// A member desktop serving its sync listener on loopback, and a phone that may dial it.
struct MemberListener {
    _member_root: TestDirectory,
    _phone_root: TestDirectory,
    phone: PairingManager,
    endpoint: String,
    member_fingerprint: String,
    phone_fingerprint: String,
    admission: SharedAdmission,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl MemberListener {
    async fn start() -> Self {
        Self::start_serving(None, false, None).await
    }

    /// A member listener dialed by `phone`, or by a new removed phone, that serves vault
    /// copies when `serve_copies` and answers Chat live reads from `chat_live`.
    async fn start_serving(
        phone: Option<PairingManager>,
        serve_copies: bool,
        chat_live: Option<ChatLiveReader>,
    ) -> Self {
        let member_root = TestDirectory::new("member");
        let phone_root = TestDirectory::new("member-phone");
        let member = PairingManager::default();
        member
            .initialize(member_root.path().to_path_buf())
            .expect("initialize member");
        let phone = phone.unwrap_or_else(|| {
            let phone = PairingManager::default();
            phone
                .initialize(phone_root.path().to_path_buf())
                .expect("initialize phone");
            phone
        });
        let fingerprint = |manager: &PairingManager| {
            certificate_fingerprint(manager.certificate().expect("certificate").as_ref())
        };
        let member_fingerprint = fingerprint(&member);
        let phone_fingerprint = fingerprint(&phone);
        let admission: SharedAdmission = std::sync::Arc::new(std::sync::Mutex::new(Some(
            admission_with(&phone_fingerprint, false),
        )));
        let source = admission.clone();
        let admission_source: MemberAdmissionSource = std::sync::Arc::new(move || {
            let current = source.lock().expect("admission").clone();
            Box::pin(async move { Ok(current) })
        });
        let open: OpenHubVault = std::sync::Arc::new(|| Box::pin(async { Ok(None) }));
        let services = server::MemberServices {
            hub: SyncHub::new(open, tokio::sync::watch::Sender::new(0)),
            admission: admission_source.clone(),
            lan: LanAdmission::default(),
            bundles: serve_copies.then(|| snapshot_copies(member_root.path().to_path_buf())),
            chat_live: chat_live.map(|reader| {
                ChatLiveRoutes::new(
                    admission_source,
                    reader,
                    std::sync::Arc::new(|_| Box::pin(async { Ok(ChatApprovalAnswer::NotHere) })),
                    tokio::sync::watch::Sender::new(0).subscribe(),
                )
            }),
        };
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind member listener");
        let endpoint = listener.local_addr().expect("member endpoint").to_string();
        let (shutdown, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(server::serve_member(
            listener.into(),
            server::limits::ConnectionLimits::default(),
            LoopbackPolicy::Allow,
            member,
            services,
            receiver,
        ));
        Self {
            _member_root: member_root,
            _phone_root: phone_root,
            phone,
            endpoint,
            member_fingerprint,
            phone_fingerprint,
            admission,
            shutdown: Some(shutdown),
        }
    }

    /// Replaces the admission the listener reads for its next connection.
    fn admit(&self, admission: MemberAdmission) {
        *self.admission.lock().expect("admission") = Some(admission);
    }

    async fn request(&self, message: ControlMessage) -> Result<ControlMessage, String> {
        member_sync_request(
            &self.phone,
            std::slice::from_ref(&self.endpoint),
            &self.member_fingerprint,
            message,
        )
        .await
    }

    /// The id of the phone that dials this listener.
    fn phone_id(&self) -> String {
        derived_id(&self.phone_fingerprint)
    }

    /// This listener as a vault copy source.
    fn source(&self) -> BundleSource {
        BundleSource::Member {
            device_id: derived_id(&self.member_fingerprint),
            endpoints: vec![self.endpoint.clone()],
            fingerprint: self.member_fingerprint.clone(),
        }
    }
}

/// The archive bytes every test snapshot copy holds.
const MEMBER_COPY: &[u8] = b"member snapshot copy";

/// Snapshot copies written under `root`, built for the request as the app builds them.
fn snapshot_copies(root: PathBuf) -> server::MemberBundles {
    server::MemberBundles::new(std::sync::Arc::new(
        move |request: server::SnapshotRequest| {
            let root = root.clone();
            Box::pin(async move {
                let transfer_id = random_token("transfer")?;
                let archive_path = root.join(format!("{transfer_id}.zip"));
                fs::write(&archive_path, MEMBER_COPY).map_err(|error| error.to_string())?;
                let metadata = BundleMetadata {
                    protocol_version: PROTOCOL_VERSION,
                    compatibility: super::super::super::protocol::test_compatibility(),
                    vault_id: request.vault_id,
                    device_id: request.device_id,
                    transfer_id,
                    archive_bytes: MEMBER_COPY.len() as u64,
                    archive_sha256: sha256_file(&archive_path)?,
                    derived_state_stale: false,
                };
                Ok(server::PreparedSnapshot {
                    metadata,
                    archive_path,
                })
            })
        },
    ))
}

fn bundle_request(device_id: &str) -> ControlMessage {
    ControlMessage::RequestBundle {
        protocol_version: PROTOCOL_VERSION,
        compatibility: super::super::super::protocol::test_compatibility(),
        vault_id: VAULT.to_string(),
        device_id: device_id.to_string(),
    }
}

impl Drop for MemberListener {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

/// Admission of a log that enrolled the phone with `fingerprint`, removed when `removed`.
fn admission_with(fingerprint: &str, removed: bool) -> MemberAdmission {
    MemberAdmission::new(
        VAULT,
        &enrolling_view(fingerprint, removed),
        &std::collections::BTreeSet::new(),
    )
}

/// Admission of a log that enrolled the phone with `fingerprint`, which this installation
/// quarantined.
fn admission_quarantining(fingerprint: &str) -> MemberAdmission {
    MemberAdmission::new(
        VAULT,
        &enrolling_view(fingerprint, false),
        &std::collections::BTreeSet::from([derived_id(fingerprint)]),
    )
}

fn enrolling_view(fingerprint: &str, removed: bool) -> AuthorizationView {
    AuthorizationView {
        epoch: 1,
        revision: 3,
        entry_hash: [7; 32],
        anchor_device_id: "device-desktop".to_string(),
        frozen_at: None,
        catch_up: None,
        charter: [8; 32],
        recovery_admin_key: AdminPublicKey::from_bytes([9; 32]),
        kit_admin_key: AdminPublicKey::from_bytes([9; 32]),
        retired_admin_keys: std::collections::BTreeSet::new(),
        offered_admin_keys: std::collections::BTreeSet::new(),
        devices: vec![EnrolledDevice {
            device_id: derived_id(fingerprint),
            device_key: DevicePublicKey::from_bytes([3; 32]),
            tls_fingerprint: decode_certificate_fingerprint(fingerprint).expect("fingerprint"),
            label: None,
            kind: SyncDeviceKind::Mobile,
            role: ganbaru_sync_contracts::DeviceRole::Member,
            enrolled_revision: 2,
            removed_revision: removed.then_some(3),
            may_return: false,
            held: false,
            encryption_key: None,
        }],
        discovery_key: [5; 32],
        previous_discovery_key: None,
        key_epoch: 0,
        recovery_encryption_key: None,
        pending_removal: None,
        server: None,
        closed_revision: None,
        owner: ganbaru_contacts::PersonPublicKey::from_bytes([3; 32]),
    }
}

fn hello(device_id: &str) -> ControlMessage {
    ControlMessage::SyncHello {
        protocol_version: PROTOCOL_VERSION,
        space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT).to_hex(),
        device_id: device_id.to_string(),
        manifest_version: 1,
        stored: Vec::new(),
        probe: None,
        listening: Vec::new(),
        build: None,
    }
}

fn refused_with(response: &ControlMessage, expected: &str) -> bool {
    matches!(response, ControlMessage::Error { code, retryable: false, .. } if code == expected)
}

#[tokio::test]
async fn an_enrolled_member_reaches_the_hub_of_a_member_listener() {
    let listener = MemberListener::start().await;
    let response = listener
        .request(hello(&listener.phone_id()))
        .await
        .expect("sync exchange");
    assert!(
        matches!(
            &response,
            ControlMessage::Error { code, retryable: true, .. } if code == "sync_unavailable"
        ),
        "{response:?}"
    );
}

#[tokio::test]
async fn a_member_listener_refuses_a_client_without_a_certificate() {
    let listener = MemberListener::start().await;
    let unauthenticated = unauthenticated_exchange(
        &listener.endpoint,
        &listener.member_fingerprint,
        hello(&listener.phone_id()),
    )
    .await;
    assert!(
        unauthenticated.is_err(),
        "a connection without a client certificate must not reach the hub"
    );
}

#[tokio::test]
async fn a_member_listener_serves_a_device_removed_before_the_handshake_record_exchange_only() {
    let listener = MemberListener::start().await;
    listener.admit(admission_with(&listener.phone_fingerprint, true));
    // A removed device still completes the handshake so it can take the records that removed
    // it, and every other request is refused.
    let response = listener.request(hello(&listener.phone_id())).await;
    assert!(
        matches!(&response, Ok(message) if refused_with(message, "member_removed")),
        "{response:?}"
    );
    let records = ControlMessage::SyncRecordGet {
        protocol_version: PROTOCOL_VERSION,
        space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT).to_hex(),
        device_id: listener.phone_id(),
        hashes: Vec::new(),
        writers: Vec::new(),
    };
    let response = listener.request(records).await.expect("record exchange");
    assert!(
        !refused_with(&response, "member_removed"),
        "record exchange reaches the hub: {response:?}"
    );
}

#[tokio::test]
async fn a_member_listener_rechecks_the_log_after_the_handshake() {
    let listener = MemberListener::start().await;
    listener
        .request(hello(&listener.phone_id()))
        .await
        .expect("admitted before the removal");
    // The handshake reuses the admission it read moments ago, so the fresh read refuses.
    listener.admit(admission_with(&listener.phone_fingerprint, true));
    let response = listener.request(hello(&listener.phone_id())).await;
    assert!(
        matches!(&response, Ok(message) if refused_with(message, "member_removed")),
        "{response:?}"
    );
    *listener.admission.lock().expect("admission") = None;
    assert!(
        listener.request(hello(&listener.phone_id())).await.is_err(),
        "a listener whose vault does not run sync answers nothing"
    );
}

#[tokio::test]
async fn a_member_listener_refuses_pairing_snapshot_contact_and_foreign_device_frames() {
    let listener = MemberListener::start().await;
    let acknowledgement = ControlMessage::ActivationAcknowledged {
        transfer_id: "transfer-1".to_string(),
    };
    for (message, code) in [
        (acknowledgement, "sync_only"),
        (super::contact_request_message("request-1"), "sync_only"),
        (hello("device-other"), "member_device_mismatch"),
    ] {
        let response = listener.request(message).await.expect("answered refusal");
        assert!(refused_with(&response, code), "{code}: {response:?}");
    }
}

#[tokio::test]
async fn a_member_client_refuses_a_listener_with_another_certificate() {
    let listener = MemberListener::start().await;
    let wrong = "0".repeat(64);
    let reached = member_sync_request(
        &listener.phone,
        std::slice::from_ref(&listener.endpoint),
        &wrong,
        hello(&listener.phone_id()),
    )
    .await;
    assert!(
        reached.is_err(),
        "the client must refuse a listener whose certificate the log did not enroll"
    );
}

#[tokio::test]
async fn the_coordinator_serves_nothing_to_a_device_the_log_removed() {
    let open: OpenHubVault = std::sync::Arc::new(|| Box::pin(async { Ok(None) }));
    let hub = SyncHub::new(open, tokio::sync::watch::Sender::new(0));
    let admission: SharedAdmission = std::sync::Arc::new(std::sync::Mutex::new(None));
    let source = admission.clone();
    let pair = LocalPair::start_with_sealer(
        Some(hub),
        server::limits::ConnectionLimits::default(),
        EnrollmentApprovals::default(),
        LanAdmission::default(),
        test_enrollment_sealer(),
        None,
        Some(std::sync::Arc::new(move || {
            let current = source.lock().expect("admission").clone();
            Box::pin(async move { Ok(current) })
        })),
    )
    .await;
    pair.enroll().await;
    let phone_fingerprint =
        certificate_fingerprint(pair.phone.certificate().expect("certificate").as_ref());
    *admission.lock().expect("admission") = Some(admission_with(&phone_fingerprint, false));
    let pull = || {
        sync_request(
            &pair.phone,
            ControlMessage::SyncWait {
                protocol_version: PROTOCOL_VERSION,
                space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT).to_hex(),
                device_id: derived_id(&certificate_fingerprint(
                    pair.phone.certificate().expect("certificate").as_ref(),
                )),
                known: Vec::new(),
            },
        )
    };
    let served = pull().await.expect("sync exchange");
    assert!(
        !refused_with(&served, "member_removed"),
        "an enrolled device reaches the hub: {served:?}"
    );

    // Another admin removed the phone; the coordinator's pairing still lists it as enrolled.
    *admission.lock().expect("admission") = Some(admission_with(&phone_fingerprint, true));
    let key = request_person_key(&pair.phone)
        .await
        .expect("person key exchange");
    assert!(refused_with(&key, "member_removed"), "{key:?}");
    let pulled = pull().await.expect("sync exchange");
    assert!(refused_with(&pulled, "member_removed"), "{pulled:?}");
    let metadata = pair.register_bundle(b"whole-vault bundle", "transfer-removed");
    let download = download_bundle(
        &pair.phone,
        &BundleSource::Coordinator,
        metadata,
        &TransferCancellation::default(),
    )
    .await;
    assert!(
        download.is_err_and(|error| error.to_string().contains("removed from the vault")),
        "a removed device downloads no bundle"
    );
}

/// An enrolled phone and a coordinator whose log admission is whatever `admission` holds when a
/// request arrives.
async fn coordinator_reading(admission: &SharedAdmission) -> LocalPair {
    let source = admission.clone();
    let pair = LocalPair::start_with_sealer(
        None,
        server::limits::ConnectionLimits::default(),
        EnrollmentApprovals::default(),
        LanAdmission::default(),
        test_enrollment_sealer(),
        None,
        Some(std::sync::Arc::new(move || {
            let current = source.lock().expect("admission").clone();
            Box::pin(async move { Ok(current) })
        })),
    )
    .await;
    pair.enroll().await;
    pair
}

/// The error code of a coordinator answer, and whether it may be retried.
fn error_of(response: &ControlMessage) -> Option<(&str, bool)> {
    match response {
        ControlMessage::Error {
            code, retryable, ..
        } => Some((code.as_str(), *retryable)),
        _ => None,
    }
}

#[tokio::test]
async fn the_coordinator_gives_a_held_device_no_copy_or_person_key() {
    let admission: SharedAdmission = std::sync::Arc::new(std::sync::Mutex::new(None));
    let pair = coordinator_reading(&admission).await;
    let phone_fingerprint =
        certificate_fingerprint(pair.phone.certificate().expect("certificate").as_ref());
    // A frozen contest holds the phone; its pairing and the selected log still list it.
    let mut view = enrolling_view(&phone_fingerprint, false);
    view.devices[0].held = true;
    *admission.lock().expect("admission") = Some(MemberAdmission::new(
        VAULT,
        &view,
        &std::collections::BTreeSet::new(),
    ));

    let key = request_person_key(&pair.phone)
        .await
        .expect("person key exchange");
    assert_eq!(error_of(&key), Some(("device_held", true)), "{key:?}");
    let prepared = prepare_copy(&pair.phone).await;
    assert!(
        prepared
            .as_ref()
            .is_err_and(|error| error.to_string().contains("contest holds")),
        "{prepared:?}"
    );
    let metadata = pair.register_bundle(b"whole-vault bundle", "transfer-held");
    let download = download_bundle(
        &pair.phone,
        &BundleSource::Coordinator,
        metadata,
        &TransferCancellation::default(),
    )
    .await;
    assert!(
        download
            .as_ref()
            .is_err_and(|error| error.to_string().contains("contest holds")),
        "a held device downloads no bundle: {download:?}"
    );
}

#[tokio::test]
async fn enrolled_device_outside_the_log_keeps_its_first_copy() {
    // The log enrolled only another device: the phone was enrolled before its enrollment was
    // sequenced, so its certificate is unknown to the log.
    let admission: SharedAdmission = std::sync::Arc::new(std::sync::Mutex::new(Some(
        admission_with(&"0".repeat(64), false),
    )));
    let pair = coordinator_reading(&admission).await;

    let metadata = pair.register_bundle(b"first vault copy", "transfer-first");
    let staged = download_bundle(
        &pair.phone,
        &BundleSource::Coordinator,
        metadata,
        &TransferCancellation::default(),
    )
    .await
    .expect("the first copy downloads");
    assert_eq!(fs::read(staged).expect("read copy"), b"first vault copy");
    // The person key request passes the log and reaches coordinator dispatch, which this
    // listener has no coordinator for.
    let key = request_person_key(&pair.phone)
        .await
        .expect("person key exchange");
    assert_eq!(
        error_of(&key),
        Some(("coordinator_unavailable", true)),
        "{key:?}"
    );
    let prepared = prepare_copy(&pair.phone).await;
    assert!(
        prepared.as_ref().is_err_and(|error| error
            .to_string()
            .contains("coordinator operations are unavailable")),
        "{prepared:?}"
    );
}

#[tokio::test]
async fn the_coordinator_serves_nothing_while_its_log_admission_cannot_be_read() {
    let open: OpenHubVault = std::sync::Arc::new(|| Box::pin(async { Ok(None) }));
    let hub = SyncHub::new(open, tokio::sync::watch::Sender::new(0));
    let unreadable = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let source = unreadable.clone();
    let pair = LocalPair::start_with_sealer(
        Some(hub),
        server::limits::ConnectionLimits::default(),
        EnrollmentApprovals::default(),
        LanAdmission::default(),
        test_enrollment_sealer(),
        None,
        Some(std::sync::Arc::new(move || {
            let failing = source.load(std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move {
                if failing {
                    Err("the selected log is damaged".to_string())
                } else {
                    Ok(None)
                }
            })
        })),
    )
    .await;
    pair.enroll().await;
    unreadable.store(true, std::sync::atomic::Ordering::SeqCst);
    let unavailable = |response: &ControlMessage| {
        matches!(
            response,
            ControlMessage::Error { code, retryable: true, .. } if code == "admission_unavailable"
        )
    };
    let pulled = sync_request(
        &pair.phone,
        ControlMessage::SyncWait {
            protocol_version: PROTOCOL_VERSION,
            space_id: ganbaru_sync_contracts::SpaceId::personal(VAULT).to_hex(),
            device_id: derived_id(&certificate_fingerprint(
                pair.phone.certificate().expect("certificate").as_ref(),
            )),
            known: Vec::new(),
        },
    )
    .await
    .expect("sync exchange");
    assert!(unavailable(&pulled), "{pulled:?}");
    let key = request_person_key(&pair.phone)
        .await
        .expect("person key exchange");
    assert!(unavailable(&key), "{key:?}");
}

/// A phone enrolled with a running coordinator, and a member desktop serving copies to it.
async fn enrolled_phone_and_member() -> (LocalPair, MemberListener) {
    let pair = LocalPair::start().await;
    pair.enroll().await;
    let member = MemberListener::start_serving(Some(pair.phone.clone()), true, None).await;
    member.admit(admission_with(&member.phone_fingerprint, false));
    (pair, member)
}

fn acknowledgement_of(metadata: &BundleMetadata) -> PendingAcknowledgement {
    PendingAcknowledgement {
        vault_id: metadata.vault_id.clone(),
        device_id: metadata.device_id.clone(),
        transfer_id: metadata.transfer_id.clone(),
    }
}

#[tokio::test]
async fn a_member_listener_serves_a_vault_copy_to_an_enrolled_device() {
    let (pair, member) = enrolled_phone_and_member().await;
    let source = member.source();
    let fetched = fetch_bundle(
        &pair.phone,
        std::slice::from_ref(&source),
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
    )
    .await
    .expect("copy from the member");
    assert_eq!(fetched.source, source);
    assert_eq!(fetched.metadata.device_id, member.phone_id());
    assert_eq!(fs::read(&fetched.archive).expect("read copy"), MEMBER_COPY);

    let pending = acknowledgement_of(&fetched.metadata);
    acknowledge_activation(&pair.phone, &source, &pending)
        .await
        .expect("acknowledge the copy");
    acknowledge_activation(&pair.phone, &source, &pending)
        .await
        .expect("a repeated acknowledgement is answered");
    let fresh = fetch_bundle(
        &pair.phone,
        std::slice::from_ref(&source),
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
    )
    .await
    .expect("a later copy after the first was released");
    assert_ne!(fresh.metadata.transfer_id, fetched.metadata.transfer_id);
}

#[tokio::test]
async fn a_member_listener_gives_no_copy_to_a_removed_quarantined_or_unknown_device() {
    let listener = MemberListener::start_serving(None, true, None).await;
    listener.admit(admission_with(&listener.phone_fingerprint, true));
    let removed = listener
        .request(bundle_request(&listener.phone_id()))
        .await
        .expect("answered refusal");
    assert!(refused_with(&removed, "member_removed"), "{removed:?}");

    // A handshake may reuse the admission read moments ago; the fresh read after it refuses.
    listener.admit(admission_quarantining(&listener.phone_fingerprint));
    let quarantined = listener.request(bundle_request(&listener.phone_id())).await;
    assert!(
        quarantined
            .as_ref()
            .is_ok_and(|response| refused_with(response, "member_quarantined")),
        "{quarantined:?}"
    );

    listener.admit(admission_with(&"0".repeat(64), false));
    let unknown = listener.request(bundle_request(&listener.phone_id())).await;
    assert!(
        unknown
            .as_ref()
            .is_ok_and(|response| refused_with(response, "member_unknown")),
        "{unknown:?}"
    );

    // Once the handshake admission is read again, neither completes a handshake.
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(
        listener
            .request(bundle_request(&listener.phone_id()))
            .await
            .is_err(),
        "a device the log never enrolled completes no handshake"
    );
    listener.admit(admission_quarantining(&listener.phone_fingerprint));
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(
        listener
            .request(bundle_request(&listener.phone_id()))
            .await
            .is_err(),
        "a quarantined device completes no handshake"
    );
}

#[tokio::test]
async fn a_device_falls_back_from_an_unreachable_coordinator_to_a_member() {
    let (mut pair, member) = enrolled_phone_and_member().await;
    if let Some(shutdown) = pair.shutdown.take() {
        let _ = shutdown.send(());
    }
    // Lets the coordinator's accept loop observe the shutdown and close its socket.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let fetched = fetch_bundle(
        &pair.phone,
        &[BundleSource::Coordinator, member.source()],
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
    )
    .await
    .expect("copy from the member after the coordinator failed");
    assert_eq!(fetched.source, member.source());
    assert_eq!(fs::read(&fetched.archive).expect("read copy"), MEMBER_COPY);
}

#[tokio::test]
async fn a_failed_copy_reports_the_coordinator_error_first() {
    let (mut pair, member) = enrolled_phone_and_member().await;
    if let Some(shutdown) = pair.shutdown.take() {
        let _ = shutdown.send(());
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    member.admit(admission_with(&member.phone_fingerprint, true));
    let error = fetch_bundle_within(
        &pair.phone,
        &[BundleSource::Coordinator, member.source()],
        super::super::super::protocol::test_compatibility(),
        &TransferCancellation::default(),
        RetryWindow {
            window: Duration::ZERO,
            pause: Duration::ZERO,
        },
    )
    .await
    .expect_err("no source serves a copy");
    assert!(
        !error.contains("removed"),
        "the device it enrolled with explains the failure: {error}"
    );
}

/// A live reader that answers one page for `"assignment-here"` and nothing else.
fn live_reader() -> ChatLiveReader {
    std::sync::Arc::new(|query| {
        Box::pin(async move {
            if query.assignment_id != "assignment-here" {
                return Ok(ChatLiveAnswer::NotHere);
            }
            Ok(ChatLiveAnswer::Page(ChatLivePage {
                payload: "{\"turnId\":\"turn-1\"}".to_string(),
                change_cursor: query.after_change.unwrap_or(0) + 1,
                has_more: false,
                reset_required: false,
                settled: false,
            }))
        })
    })
}

fn live_read(device_id: &str, assignment_id: &str) -> ControlMessage {
    ControlMessage::ChatLiveRead {
        protocol_version: PROTOCOL_VERSION,
        vault_id: VAULT.to_string(),
        device_id: device_id.to_string(),
        assignment_id: assignment_id.to_string(),
        after_change: Some(4),
        wait: false,
    }
}

#[tokio::test]
async fn a_member_listener_serves_the_live_execution_it_runs_to_an_enrolled_phone() {
    let listener = MemberListener::start_serving(None, false, Some(live_reader())).await;
    let response = listener
        .request(live_read(&listener.phone_id(), "assignment-here"))
        .await
        .expect("live read");
    assert_eq!(
        response,
        ControlMessage::ChatLive {
            payload: "{\"turnId\":\"turn-1\"}".to_string(),
            change_cursor: 5,
            has_more: false,
            reset_required: false,
            settled: false,
        }
    );
    let elsewhere = listener
        .request(live_read(&listener.phone_id(), "assignment-elsewhere"))
        .await
        .expect("live read");
    assert!(
        refused_with(&elsewhere, CHAT_LIVE_NOT_HERE_CODE),
        "{elsewhere:?}"
    );
}

#[tokio::test]
async fn a_member_listener_refuses_live_reads_from_a_quarantined_or_mismatched_phone() {
    let listener = MemberListener::start_serving(None, false, Some(live_reader())).await;
    let mismatched = listener
        .request(live_read(
            &derived_id(&listener.member_fingerprint),
            "assignment-here",
        ))
        .await;
    assert!(
        !matches!(mismatched, Ok(ControlMessage::ChatLive { .. })),
        "a device naming another device must not read: {mismatched:?}"
    );
    listener.admit(admission_quarantining(&listener.phone_fingerprint));
    let quarantined = listener
        .request(live_read(&listener.phone_id(), "assignment-here"))
        .await;
    assert!(
        !matches!(quarantined, Ok(ControlMessage::ChatLive { .. })),
        "a quarantined device must not read: {quarantined:?}"
    );
}

#[tokio::test]
async fn a_member_listener_without_live_reads_does_not_answer_them() {
    let listener = MemberListener::start().await;
    let response = listener
        .request(live_read(&listener.phone_id(), "assignment-here"))
        .await;
    assert!(
        !matches!(response, Ok(ControlMessage::ChatLive { .. })),
        "{response:?}"
    );
}
