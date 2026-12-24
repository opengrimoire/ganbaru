//! Device enrollment by certificate: a device the person links after a project was shared
//! joins the shared space through the personal enrollment table, with or without the person
//! key, and a request no device may prove stays unanswered.

use super::*;
use crate::outbox::Outbox;
use ganbaru_sync::domains::enrollment::{EnrollmentIssue, encode_hex};
use ganbaru_sync_contracts::{
    AdminPublicKey, DeviceCertificate, DeviceKeyPair, DeviceKind as CertifiedKind,
    EncryptionKeyPair, PersonDevice, Proposal, ProposalRejection, SignedProposal,
    sign_device_certificate, sign_device_proposal, tls_fingerprint,
};

const TOWER: &str = "device-tower";

/// The context of `space` for the test person.
fn context(space: SpaceId) -> SpaceContext {
    SpaceContext {
        space,
        person_key: person().public_key(),
    }
}

/// Whether the selected log of `space` on `device` holds `device_id` live; false while the
/// device holds no such space.
async fn holds(device: &Device, space: SpaceId, device_id: &str) -> bool {
    let mut conn = acquire(&device.pool).await.expect("connection");
    match Engine::vault()
        .authorization(&mut conn, &context(space))
        .await
    {
        Err(ganbaru_sync::SyncError::UnknownSpace) => false,
        view => view.expect("read authorization").is_some_and(|view| {
            view.devices
                .iter()
                .any(|device| device.device_id == device_id && device.removed_revision.is_none())
        }),
    }
}

async fn enrollment_rows(device: &Device) -> Vec<(String, Option<String>)> {
    sqlx::query_as("SELECT key, proposal FROM device_enrollments ORDER BY key")
        .fetch_all(&device.pool)
        .await
        .expect("read device enrollments")
}

async fn has_writer(device: &Device, space: SpaceId) -> bool {
    device
        .state
        .lock()
        .await
        .spaces
        .states
        .get(&space)
        .is_some_and(|state| state.writer.is_some())
}

impl Device {
    /// Replaces the vault database of this device, which has not run a pass yet, with a
    /// snapshot copy of `sender`'s vault, as the enrollment flow delivers one.
    async fn receive_snapshot(&mut self, sender: &Device) {
        let copy = self.host.0.root.join("received.sqlite");
        crate::backup::vacuum_database(&sender.pool, &copy)
            .await
            .expect("copy the sender's vault");
        crate::backup::prepare_snapshot_copy(&copy)
            .await
            .expect("prepare the snapshot copy");
        self.pool.close().await;
        self.host
            .0
            .pools
            .close_all()
            .await
            .expect("close the vault");
        let database = self.host.active_database_path().expect("database path");
        for suffix in ["", "-wal", "-shm"] {
            let path = PathBuf::from(format!("{}{suffix}", database.display()));
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => panic!("remove {}: {error}", path.display()),
            }
        }
        std::fs::rename(&copy, &database).expect("install the snapshot copy");
        self.pool = self.host.connect_for_sync().await.expect("open vault");
    }
}

/// A pair sharing the project `one`, and a third computer enrolled with the coordinator after the
/// share from a snapshot of its vault, which opens the person key when `holds_person_key`.
async fn shared_then_enrolled(holds_person_key: bool) -> (Pair, Device, SignedCharter) {
    let pair = Pair::enrolled().await;
    pair.coordinator.add_project("one", 0).await;
    pair.settle().await;
    let charter = pair.share("one").await;
    pair.settle().await;
    let link = Link::new();
    let mut tower =
        Device::with_person_key(TOWER, link.dialer(&pair.coordinator), holds_person_key).await;
    link_to(&pair.coordinator, &tower, "Tower").await;
    tower.receive_snapshot(&pair.coordinator).await;
    (pair, tower, charter)
}

/// Runs passes on the three devices until `tower` holds the project `one` of `space` with a
/// writer of its own, and the coordinator dropped the answered request.
async fn settle_enrollment(pair: &Pair, tower: &Device, space: SpaceId) {
    for _ in 0..3 * SETTLE_ROUNDS {
        pair.coordinator.pass().await;
        pair.member.pass().await;
        tower.pass().await;
        if holds(tower, space, tower.id()).await
            && tower.count("projects", "one").await == 1
            && has_writer(tower, space).await
            && enrollment_rows(&pair.coordinator).await.is_empty()
        {
            return;
        }
    }
    panic!(
        "the tower never joined the shared space: held {}, project {}, writer {}, requests {:?}, tower requests {:?}, tower status {:?}, spaces {:?}",
        holds(tower, space, tower.id()).await,
        tower.count("projects", "one").await,
        has_writer(tower, space).await,
        enrollment_rows(&pair.coordinator).await,
        enrollment_rows(tower).await,
        tower.status(),
        tower.runtime.space_statuses(),
    );
}

/// Asserts that every device of the space holds the tower and that a task the tower adds
/// reaches the coordinator.
async fn tower_writes(pair: &Pair, tower: &Device, space: SpaceId) {
    for device in [&pair.coordinator, &pair.member, tower] {
        let mut held = false;
        for _ in 0..SETTLE_ROUNDS {
            if holds(device, space, tower.id()).await {
                held = true;
                break;
            }
            pair.coordinator.pass().await;
            pair.member.pass().await;
            tower.pass().await;
        }
        assert!(held, "{} holds the tower", device.host.0.device_id);
    }
    tower.add_task("one", "tower-task", 0).await;
    for _ in 0..SETTLE_ROUNDS {
        tower.pass().await;
        pair.coordinator.pass().await;
        pair.member.pass().await;
        if pair.member.count("project_tasks", "tower-task").await == 1 {
            break;
        }
    }
    assert_eq!(
        pair.coordinator.count("project_tasks", "tower-task").await,
        1
    );
    assert_eq!(pair.member.count("project_tasks", "tower-task").await, 1);
}

#[test]
fn a_computer_enrolled_after_a_share_joins_the_shared_space() {
    block_on(|| async {
        let (pair, tower, charter) = shared_then_enrolled(true).await;
        let space = charter.charter.space;
        assert!(!holds(&tower, space, tower.id()).await);
        settle_enrollment(&pair, &tower, space).await;
        tower_writes(&pair, &tower, space).await;
    });
}

#[test]
fn a_device_without_the_person_key_joins_the_shared_space() {
    block_on(|| async {
        let (pair, tower, charter) = shared_then_enrolled(false).await;
        let space = charter.charter.space;
        settle_enrollment(&pair, &tower, space).await;
        tower_writes(&pair, &tower, space).await;
    });
}

/// Writes a request on `device` for `certificate`, signed by `signer`, in the space of
/// `charter`.
async fn write_request(
    device: &Device,
    charter: &SignedCharter,
    certificate: &DeviceCertificate,
    signer: &PersonKeyPair,
) -> String {
    let issue = EnrollmentIssue {
        charter: charter.clone(),
        certificate: sign_device_certificate(certificate, signer).expect("sign certificate"),
    };
    let (charter_text, certificate_text) = issue.encode();
    sqlx::query(
        "INSERT INTO device_enrollments (key, charter, certificate, proposal)
         VALUES (?, ?, ?, NULL)",
    )
    .bind(issue.key())
    .bind(charter_text)
    .bind(certificate_text)
    .execute(&device.pool)
    .await
    .expect("write request");
    issue.key()
}

#[test]
fn requests_no_device_may_prove_stay_unanswered() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        let charter = pair.share("one").await;
        pair.settle().await;

        // A device the personal log never enrolled, under the id of its own certificate.
        const GHOST: &str = "d-5g2c5q9xq3gz7r44gm05x0wjjsqh4n35";
        let ghost = DeviceCertificate {
            person_key: person().public_key(),
            device_id: GHOST.to_string(),
            device_key: DeviceKeyPair::from_seed(&[0x51; 32])
                .expect("ghost device key")
                .public_key(),
            tls_fingerprint: [0x52; 32],
            encryption_key: EncryptionKeyPair::generate()
                .expect("encryption key")
                .public_key(),
            device_kind: CertifiedKind::Desktop,
            issued_at_ms: 1,
        };
        // The member's own keys, in a space another person founded under that person's own
        // personal space.
        let stranger = PersonKeyPair::from_seed(&[0x53; 32]).expect("stranger seed");
        let mut foreign = charter.charter.clone();
        foreign.founder = stranger.public_key();
        foreign.kind = SpaceKind::Shared {
            parent: SpaceId::from_bytes([0x54; 16]),
            root: match &charter.charter.kind {
                SpaceKind::Shared { root, .. } => root.clone(),
                SpaceKind::Personal => unreachable!("the share founds a shared space"),
            },
        };
        foreign.space = foreign.shared_space_id().expect("shared space id");
        let foreign = sign_charter(&foreign, &stranger).expect("sign foreign charter");
        let member_key = ensure_device_key(&pair.member.host, VAULT_ID)
            .await
            .expect("member device key");
        let member_certificate = pair
            .member
            .host
            .pairing()
            .certificate()
            .expect("member certificate");
        let own = DeviceCertificate {
            person_key: stranger.public_key(),
            device_id: pair.member.id().to_string(),
            device_key: member_key,
            tls_fingerprint: tls_fingerprint(member_certificate.as_ref()),
            encryption_key: EncryptionKeyPair::generate()
                .expect("encryption key")
                .public_key(),
            device_kind: CertifiedKind::Desktop,
            issued_at_ms: 1,
        };
        let ghost_key = write_request(&pair.coordinator, &charter, &ghost, &person()).await;
        let foreign_key = write_request(&pair.coordinator, &foreign, &own, &stranger).await;
        pair.settle().await;
        pair.settle().await;

        let mut expected = vec![(ghost_key, None), (foreign_key, None)];
        expected.sort();
        for device in [&pair.coordinator, &pair.member] {
            assert_eq!(enrollment_rows(device).await, expected);
            assert!(!holds(device, charter.charter.space, GHOST).await);
            let spaces: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM sync_spaces WHERE space_id = ?")
                    .bind(foreign.charter.space.as_bytes().as_slice())
                    .fetch_one(&device.pool)
                    .await
                    .expect("count spaces");
            assert_eq!(spaces, 0, "nothing installs the foreign charter");
        }
    });
}

/// Removes `device_id` from the personal space through the coordinator, which anchors it.
async fn remove_from_personal(coordinator: &Device, device_id: &str) {
    let personal = SpaceId::personal(VAULT_ID);
    let keys = coordinator.host.key_store().expect("key store");
    let admin = read_admin_key(keys.as_ref(), VAULT_ID, &personal)
        .expect("read admin key")
        .expect("personal admin key");
    let mut state = coordinator.state.lock().await;
    let writer = state.writer.as_mut().expect("personal writer");
    let mut conn = acquire(&coordinator.pool).await.expect("connection");
    authority::remove(
        &Engine::vault(),
        &mut conn,
        &context(personal),
        &admin,
        &mut writer.local(),
        device_id,
        crate::now_ms().expect("clock"),
    )
    .await
    .expect("remove from the personal space");
}

/// Whether the selected log of `space` on `device` holds `device_id` removed.
async fn holds_removed(device: &Device, space: SpaceId, device_id: &str) -> bool {
    let mut conn = acquire(&device.pool).await.expect("connection");
    Engine::vault()
        .authorization(&mut conn, &context(space))
        .await
        .expect("read authorization")
        .is_some_and(|view| {
            view.devices
                .iter()
                .any(|device| device.device_id == device_id && device.removed_revision.is_some())
        })
}

/// A request certifying `device` in the space of `charter`, as the issuing step writes it,
/// and the proof `device` would write back, signed with its own device and TLS keys.
fn proven_request(device: &Device, charter: &SignedCharter) -> (EnrollmentIssue, SignedProposal) {
    let keys = device.host.key_store().expect("key store");
    let device_key = crate::writer::ensure_device_key(keys.as_ref(), VAULT_ID).expect("device key");
    let (_, tls) = device.host.pairing().identity().expect("TLS identity");
    let certificate = DeviceCertificate {
        person_key: person().public_key(),
        device_id: device.host.0.device_id.clone(),
        device_key: device_key.public_key(),
        tls_fingerprint: tls_fingerprint(tls.certificate.as_ref()),
        encryption_key: EncryptionKeyPair::generate()
            .expect("encryption key")
            .public_key(),
        device_kind: CertifiedKind::Desktop,
        issued_at_ms: 1,
    };
    let issue = EnrollmentIssue {
        charter: charter.clone(),
        certificate: sign_device_certificate(&certificate, &person()).expect("sign certificate"),
    };
    let proven = PersonDevice::prove(
        issue.certificate.clone(),
        tls.certificate.to_vec(),
        tls.private_key.secret_der(),
    )
    .expect("prove the certificate");
    let proposal = sign_device_proposal(
        &Proposal {
            space: charter.charter.space,
            charter: charter.hash(),
            author: AdminPublicKey::from_bytes(*device_key.public_key().as_bytes()),
            created_at_ms: 1,
            entry: Entry::PersonDevice(proven),
        },
        &device_key,
    )
    .expect("sign the proposal");
    (issue, proposal)
}

/// Writes the proven request on `device` and queues its proof in `device`'s outbox of the
/// space, as a pass that forwarded it before the removal would have left them.
async fn plant_proof(device: &Device, issue: &EnrollmentIssue, proposal: &SignedProposal) {
    let (charter_text, certificate_text) = issue.encode();
    sqlx::query(
        "INSERT INTO device_enrollments (key, charter, certificate, proposal)
         VALUES (?, ?, ?, ?)",
    )
    .bind(issue.key())
    .bind(charter_text)
    .bind(certificate_text)
    .bind(encode_hex(&proposal.encode()))
    .execute(&device.pool)
    .await
    .expect("write the proven request");
    let path = outbox_path(device, issue.space());
    let mut outbox = Outbox::load(&path).expect("load outbox");
    assert!(outbox.add(proposal.clone()).expect("queue the proof"));
}

fn outbox_path(device: &Device, space: SpaceId) -> PathBuf {
    device
        .host
        .sync_files(VAULT_ID)
        .expect("sync files")
        .space(&space)
        .outbox_path()
}

/// Whether `device`'s outbox of `space` still holds `proposal` waiting for the anchor.
fn waits(device: &Device, space: SpaceId, proposal: &SignedProposal) -> bool {
    Outbox::load(&outbox_path(device, space))
        .expect("load outbox")
        .get(&proposal.hash())
        .is_some_and(|entry| entry.pending())
}

async fn holds_request(device: &Device, key: &str) -> bool {
    enrollment_rows(device)
        .await
        .iter()
        .any(|(stored, _)| stored == key)
}

#[test]
fn a_device_the_personal_space_removed_never_joins_a_shared_space() {
    block_on(|| async {
        // The member does not open the person key, as a server, so the issuing step never
        // runs there and only forwarding can drop what the removal made stale.
        let pair = Pair::enrolled_with(false).await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        let charter = pair.share("one").await;
        pair.settle().await;
        let space = charter.charter.space;
        let link = Link::new();
        let tower = Device::new(TOWER, link.dialer(&pair.coordinator)).await;
        link_to(&pair.coordinator, &tower, "Tower").await;
        pair.settle().await;
        let (issue, proposal) = proven_request(&tower, &charter);

        remove_from_personal(&pair.coordinator, tower.id()).await;
        pair.settle().await;
        assert!(holds_removed(&pair.member, SpaceId::personal(VAULT_ID), tower.id()).await);

        // The anchor refuses the proof itself, whichever path brings it.
        {
            let mut state = pair.coordinator.state.lock().await;
            let writer = state
                .spaces
                .states
                .get_mut(&space)
                .and_then(|space| space.writer.as_mut())
                .expect("shared writer");
            let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
            let outcome = authority::sequence(
                &Engine::vault(),
                &mut conn,
                &context(space),
                &mut writer.local(),
                &proposal,
                crate::now_ms().expect("clock"),
            )
            .await
            .expect("sequence the proof");
            assert_eq!(outcome, Err(ProposalRejection::DeviceRemoved));
        }

        // A request and a queued proof left from before the removal are dropped by the next
        // pass of a device without the person key, and by the anchor's.
        plant_proof(&pair.member, &issue, &proposal).await;
        pair.member.pass().await;
        assert!(!waits(&pair.member, space, &proposal));
        assert!(!holds_request(&pair.member, &issue.key()).await);
        plant_proof(&pair.coordinator, &issue, &proposal).await;
        pair.coordinator.pass().await;
        assert!(!waits(&pair.coordinator, space, &proposal));
        pair.settle().await;
        for device in [&pair.coordinator, &pair.member] {
            assert!(!holds(device, space, tower.id()).await);
            assert!(!holds_request(device, &issue.key()).await);
        }
    });
}

#[test]
fn a_device_the_personal_space_removes_leaves_the_shared_space_it_joined() {
    block_on(|| async {
        let (pair, tower, charter) = shared_then_enrolled(true).await;
        let space = charter.charter.space;
        settle_enrollment(&pair, &tower, space).await;

        remove_from_personal(&pair.coordinator, tower.id()).await;
        for _ in 0..SETTLE_ROUNDS {
            pair.coordinator.pass().await;
            pair.member.pass().await;
            if holds_removed(&pair.coordinator, space, tower.id()).await
                && holds_removed(&pair.member, space, tower.id()).await
            {
                break;
            }
        }
        assert!(holds_removed(&pair.coordinator, space, tower.id()).await);
        assert!(holds_removed(&pair.member, space, tower.id()).await);
        assert!(holds(&pair.member, space, pair.coordinator.id()).await);
        assert!(holds(&pair.member, space, pair.member.id()).await);
    });
}
