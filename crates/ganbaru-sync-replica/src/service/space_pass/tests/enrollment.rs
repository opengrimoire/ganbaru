//! Device enrollment by certificate: a device the person links after a project was shared
//! joins the shared space through the personal enrollment table, with or without the person
//! key, and a request no device may prove stays unanswered.

use super::*;
use ganbaru_sync::domains::enrollment::EnrollmentIssue;
use ganbaru_sync_contracts::{
    DeviceCertificate, DeviceKeyPair, DeviceKind as CertifiedKind, EncryptionKeyPair,
    sign_device_certificate, tls_fingerprint,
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
    /// snapshot copy of `sender`'s vault, as the linking flow delivers one.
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

/// A pair sharing the project `one`, and a third computer linked to the coordinator after the
/// share from a snapshot of its vault, which opens the person key when `holds_person_key`.
async fn shared_then_linked(holds_person_key: bool) -> (Pair, Device, SignedCharter) {
    let pair = Pair::linked().await;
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
        if holds(tower, space, TOWER).await
            && tower.count("projects", "one").await == 1
            && has_writer(tower, space).await
            && enrollment_rows(&pair.coordinator).await.is_empty()
        {
            return;
        }
    }
    panic!(
        "the tower never joined the shared space: held {}, project {}, writer {}, requests {:?}, tower requests {:?}, tower status {:?}, spaces {:?}",
        holds(tower, space, TOWER).await,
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
            if holds(device, space, TOWER).await {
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
fn a_computer_linked_after_a_share_joins_the_shared_space() {
    block_on(|| async {
        let (pair, tower, charter) = shared_then_linked(true).await;
        let space = charter.charter.space;
        assert!(!holds(&tower, space, TOWER).await);
        settle_enrollment(&pair, &tower, space).await;
        tower_writes(&pair, &tower, space).await;
    });
}

#[test]
fn a_device_without_the_person_key_joins_the_shared_space() {
    block_on(|| async {
        let (pair, tower, charter) = shared_then_linked(false).await;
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
        let pair = Pair::linked().await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        let charter = pair.share("one").await;
        pair.settle().await;

        // A device the personal log never enrolled.
        let ghost = DeviceCertificate {
            person_key: person().public_key(),
            device_id: "device-ghost".to_string(),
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
            device_id: MEMBER.to_string(),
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
            assert!(!holds(device, charter.charter.space, "device-ghost").await);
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
