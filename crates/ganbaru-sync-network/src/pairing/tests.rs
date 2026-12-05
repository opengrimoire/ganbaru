use super::*;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

/// A sync device key every enrolled test device presents.
static SYNC_DEVICE_KEY: LazyLock<String> = LazyLock::new(|| {
    crate::protocol::encode_sync_device_key(&ganbaru_sync_contracts::DevicePublicKey::from_bytes(
        [3; 32],
    ))
});

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru-sync-network-{label}-{}",
            random_token("test").expect("random test directory")
        ));
        fs::create_dir_all(&path).expect("create test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn enrollment<'a>(invitation: &'a PairingInvitation, phone: &'a StoredIdentity) -> Enrollment<'a> {
    Enrollment {
        invitation_id: &invitation.invitation_id,
        secret: &invitation.secret,
        vault_id: &invitation.vault_id,
        device_id: &phone.device_id,
        device_label: "Phone",
        device_kind: DeviceKind::Phone,
        certificate_b64: &phone.certificate,
        sync_device_key: &SYNC_DEVICE_KEY,
        sync_admin_key: None,
    }
}

/// Enrolls a fresh TLS identity and returns its device id.
fn enroll_device(manager: &PairingManager, device_label: &str, now_ms: i64) -> String {
    let identity = create_identity().expect("peer identity");
    enroll_identity(manager, "vault-1", &identity, device_label, now_ms)
        .expect("enroll device")
        .device_id
}

fn enroll_identity(
    manager: &PairingManager,
    vault_id: &str,
    identity: &StoredIdentity,
    device_label: &str,
    now_ms: i64,
) -> Result<EnrolledPeer, String> {
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            vault_id.to_string(),
            crate::protocol::test_compatibility(),
            now_ms,
        )
        .expect("invitation");
    manager.enroll_peer(
        Enrollment {
            invitation_id: &invitation.invitation_id,
            secret: &invitation.secret,
            vault_id: &invitation.vault_id,
            device_id: &identity.device_id,
            device_label,
            device_kind: if device_label == "Phone" {
                DeviceKind::Phone
            } else {
                DeviceKind::Computer
            },
            certificate_b64: &identity.certificate,
            sync_device_key: &SYNC_DEVICE_KEY,
            sync_admin_key: None,
        },
        now_ms + 1,
    )
}

#[test]
fn invitation_is_single_use_and_not_restored_after_restart() {
    let temporary = TestDirectory::new("single-use");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    assert_eq!(invitation.expires_at_ms, 180_100);
    let phone = create_identity().expect("phone identity");
    manager
        .enroll_peer(enrollment(&invitation, &phone), 101)
        .expect("enroll");
    assert!(
        manager
            .enroll_peer(enrollment(&invitation, &phone), 102)
            .unwrap_err()
            .contains("already used")
    );

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert!(
        restarted
            .enroll_peer(enrollment(&invitation, &phone), 103)
            .unwrap_err()
            .contains("unknown")
    );
}

#[test]
fn repeated_enrollment_updates_one_existing_membership() {
    let temporary = TestDirectory::new("repeat-enrollment");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = create_identity().expect("phone identity");

    for now_ms in [100, 200] {
        let invitation = manager
            .create_invitation(
                "127.0.0.1:41000".parse().expect("endpoint"),
                "vault-1".to_string(),
                crate::protocol::test_compatibility(),
                now_ms,
            )
            .expect("invitation");
        manager
            .enroll_peer(enrollment(&invitation, &phone), now_ms + 1)
            .expect("enroll same phone");
    }

    let peers = manager.enrolled_peers().expect("enrolled peers");
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].device_id, phone.device_id);
}

#[test]
fn a_claimed_device_id_that_does_not_derive_from_the_certificate_never_links() {
    let temporary = TestDirectory::new("claimed-device-id");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let phone = create_identity().expect("phone identity");
    let other = create_identity().expect("other identity");
    let own = manager.device_id().expect("device id");
    for claimed in ["device-phone", other.device_id.as_str(), own.as_str()] {
        let claim = || Enrollment {
            device_id: claimed,
            ..enrollment(&invitation, &phone)
        };
        for refused in [
            manager.verify_enrollment(&claim(), 101).map(|_| ()),
            manager.enroll_peer(claim(), 101).map(|_| ()),
        ] {
            assert_eq!(
                refused,
                Err("the device id does not match its certificate".to_string()),
                "{claimed}"
            );
        }
    }
    assert!(manager.enrolled_peers().expect("enrolled peers").is_empty());
    manager
        .enroll_peer(enrollment(&invitation, &phone), 102)
        .expect("a refused claim does not spend the invitation");
}

#[test]
fn a_coordinator_under_an_id_its_certificate_does_not_derive_is_never_pinned() {
    let phone_root = TestDirectory::new("coordinator-id-phone");
    let phone = PairingManager::default();
    phone
        .initialize(phone_root.path().to_path_buf())
        .expect("initialize phone");
    let desktop_root = TestDirectory::new("coordinator-id-desktop");
    let desktop = PairingManager::default();
    desktop
        .initialize(desktop_root.path().to_path_buf())
        .expect("initialize desktop");
    let mut invitation = desktop
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let (_, identity) = desktop.identity().expect("desktop identity");
    invitation.coordinator_device_id = create_identity().expect("other identity").device_id;
    assert_eq!(
        phone.record_coordinator(&invitation, identity.certificate.as_ref(), None),
        Err("coordinator device id does not match its certificate".to_string())
    );
    assert!(phone.coordinator_pin().expect("pin").is_none());
}

#[test]
fn revoked_peer_is_remembered_across_restart_and_removed_by_reenrollment() {
    let temporary = TestDirectory::new("revoked-peer");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = create_identity().expect("phone identity");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    manager
        .enroll_peer(enrollment(&invitation, &phone), 101)
        .expect("enroll phone");
    let phone_certificate = decode_certificate(&phone.certificate).expect("phone certificate");

    manager
        .remove_device(&phone.device_id)
        .expect("remove phone");
    assert!(manager.enrolled_peers().expect("enrolled peers").is_empty());
    assert!(
        manager
            .is_revoked_certificate(Some(&phone_certificate))
            .expect("revoked certificate")
    );

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert!(
        restarted
            .is_revoked_certificate(Some(&phone_certificate))
            .expect("persisted revoked certificate")
    );

    let invitation = restarted
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            200,
        )
        .expect("new invitation");
    restarted
        .enroll_peer(enrollment(&invitation, &phone), 201)
        .expect("reenroll phone");
    assert!(
        !restarted
            .is_revoked_certificate(Some(&phone_certificate))
            .expect("active certificate")
    );
    assert_eq!(restarted.enrolled_peers().expect("enrolled peers").len(), 1);
}

#[test]
fn stored_coordinator_pins_must_use_the_lowercase_fingerprint_format() {
    let phone_root = TestDirectory::new("coordinator-pin-format-phone");
    let phone = PairingManager::default();
    phone
        .initialize(phone_root.path().to_path_buf())
        .expect("initialize phone");
    let desktop_root = TestDirectory::new("coordinator-pin-format-desktop");
    let desktop = PairingManager::default();
    desktop
        .initialize(desktop_root.path().to_path_buf())
        .expect("initialize desktop");
    let invitation = desktop
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let (_, desktop_identity) = desktop.identity().expect("desktop identity");
    phone
        .record_coordinator(&invitation, desktop_identity.certificate.as_ref(), None)
        .expect("record coordinator");
    drop(phone);

    let state_path = phone_root.path().join(PAIRING_STATE_FILE);
    let mut stored: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).expect("read state")).expect("decode state");
    stored["coordinator"]["certificateFingerprint"] =
        serde_json::Value::from(invitation.coordinator_fingerprint.to_ascii_uppercase());
    fs::write(
        &state_path,
        serde_json::to_vec(&stored).expect("encode state"),
    )
    .expect("write state");

    let error = PairingManager::default()
        .initialize(phone_root.path().to_path_buf())
        .expect_err("reject an uppercase coordinator pin");
    assert!(
        error.contains("coordinator certificate fingerprint is invalid"),
        "{error}"
    );
}

#[test]
fn stored_peer_fingerprints_must_equal_the_recomputed_lowercase_digest() {
    fn uppercase_stored_fingerprint(root: &Path, table: &str, device_id: &str) {
        let state_path = root.join(PAIRING_STATE_FILE);
        let mut stored: serde_json::Value =
            serde_json::from_slice(&fs::read(&state_path).expect("read state"))
                .expect("decode state");
        let peer = &mut stored[table][device_id]["certificateFingerprint"];
        let uppercase = peer
            .as_str()
            .expect("stored fingerprint")
            .to_ascii_uppercase();
        *peer = serde_json::Value::from(uppercase);
        fs::write(
            &state_path,
            serde_json::to_vec(&stored).expect("encode state"),
        )
        .expect("write state");
    }
    fn restart_error(root: &Path) -> String {
        PairingManager::default()
            .initialize(root.to_path_buf())
            .expect_err("reject a fingerprint that differs from the recomputed digest")
    }

    for table in ["enrolledPeers", "revokedPeers"] {
        let temporary = TestDirectory::new("peer-fingerprint-format");
        let manager = PairingManager::default();
        manager
            .initialize(temporary.path().to_path_buf())
            .expect("initialize");
        let phone = create_identity().expect("phone identity");
        let invitation = manager
            .create_invitation(
                "127.0.0.1:41000".parse().expect("endpoint"),
                "vault-1".to_string(),
                crate::protocol::test_compatibility(),
                100,
            )
            .expect("invitation");
        manager
            .enroll_peer(enrollment(&invitation, &phone), 101)
            .expect("enroll phone");
        if table == "revokedPeers" {
            manager
                .remove_device(&phone.device_id)
                .expect("remove phone");
        }
        drop(manager);

        uppercase_stored_fingerprint(temporary.path(), table, &phone.device_id);
        let error = restart_error(temporary.path());
        let expected = if table == "enrolledPeers" {
            "enrolled peer certificate fingerprint is inconsistent"
        } else {
            "revoked peer certificate fingerprint is inconsistent"
        };
        assert!(error.contains(expected), "{table}: {error}");
    }
}

#[test]
fn enrolled_client_accepts_only_its_existing_coordinator() {
    let phone_root = TestDirectory::new("coordinator-target-phone");
    let phone = PairingManager::default();
    phone
        .initialize(phone_root.path().to_path_buf())
        .expect("initialize phone");

    let first_root = TestDirectory::new("coordinator-target-first");
    let first = PairingManager::default();
    first
        .initialize(first_root.path().to_path_buf())
        .expect("initialize first coordinator");
    let first_invitation = first
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("first invitation");
    let (_, first_identity) = first.identity().expect("first identity");
    phone
        .record_coordinator(
            &first_invitation,
            first_identity.certificate.as_ref(),
            Some("Desktop".to_string()),
        )
        .expect("record first coordinator");

    let mut refreshed = first_invitation.clone();
    refreshed.endpoint = "127.0.0.1:42000".to_string();
    phone
        .ensure_enrollment_target(&refreshed)
        .expect("same coordinator remains valid");
    phone
        .record_coordinator(
            &refreshed,
            first_identity.certificate.as_ref(),
            Some("Desktop".to_string()),
        )
        .expect("refresh coordinator endpoint");
    assert_eq!(
        phone
            .coordinator_pin()
            .expect("coordinator pin")
            .expect("coordinator")
            .endpoint,
        "127.0.0.1:42000"
    );

    let second_root = TestDirectory::new("coordinator-target-second");
    let second = PairingManager::default();
    second
        .initialize(second_root.path().to_path_buf())
        .expect("initialize second coordinator");
    let second_invitation = second
        .create_invitation(
            "127.0.0.1:43000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            200,
        )
        .expect("second invitation");
    let (_, second_identity) = second.identity().expect("second identity");

    assert!(
        phone
            .ensure_enrollment_target(&second_invitation)
            .unwrap_err()
            .contains("already enrolled with another coordinator")
    );
    assert!(
        phone
            .record_coordinator(
                &second_invitation,
                second_identity.certificate.as_ref(),
                Some("Other desktop".to_string()),
            )
            .unwrap_err()
            .contains("already enrolled with another coordinator")
    );
    let mut different_vault = refreshed.clone();
    different_vault.vault_id = "vault-2".to_string();
    assert!(
        phone
            .ensure_enrollment_target(&different_vault)
            .unwrap_err()
            .contains("already enrolled with another coordinator")
    );
    let mut different_certificate = refreshed.clone();
    different_certificate.coordinator_fingerprint =
        second_invitation.coordinator_fingerprint.clone();
    assert!(
        phone
            .ensure_enrollment_target(&different_certificate)
            .unwrap_err()
            .contains("already enrolled with another coordinator")
    );
    let mut uppercase_certificate = refreshed.clone();
    uppercase_certificate.coordinator_fingerprint =
        refreshed.coordinator_fingerprint.to_ascii_uppercase();
    assert!(
        phone
            .ensure_enrollment_target(&uppercase_certificate)
            .unwrap_err()
            .contains("already enrolled with another coordinator")
    );
    assert_eq!(
        phone
            .coordinator_pin()
            .expect("coordinator pin")
            .expect("coordinator")
            .device_id,
        first_invitation.coordinator_device_id
    );
}

/// A phone enrolled with a fresh desktop coordinator, with the coordinator's invitation and
/// certificate.
fn enrolled_phone(label: &str) -> (TestDirectory, PairingManager, PairingInvitation, Vec<u8>) {
    let phone_root = TestDirectory::new(&format!("{label}-phone"));
    let phone = PairingManager::default();
    phone
        .initialize(phone_root.path().to_path_buf())
        .expect("initialize phone");
    let desktop_root = TestDirectory::new(&format!("{label}-desktop"));
    let desktop = PairingManager::default();
    desktop
        .initialize(desktop_root.path().to_path_buf())
        .expect("initialize desktop");
    let invitation = desktop
        .create_invitation(
            "192.168.1.20:43821".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let (_, desktop_identity) = desktop.identity().expect("desktop identity");
    let certificate = desktop_identity.certificate.as_ref().to_vec();
    phone
        .record_coordinator(&invitation, &certificate, None)
        .expect("record coordinator");
    (phone_root, phone, invitation, certificate)
}

fn reported_contact(endpoints: &[&str]) -> CoordinatorContact {
    CoordinatorContact {
        last_endpoint: None,
        reported_endpoints: Some(endpoints.iter().map(ToString::to_string).collect()),
    }
}

fn pin_of(manager: &PairingManager) -> CoordinatorPin {
    manager
        .coordinator_pin()
        .expect("coordinator pin")
        .expect("coordinator")
}

#[test]
fn a_pin_without_contact_fields_loads_as_a_pin_before_its_first_exchange() {
    let (phone_root, phone, invitation, _) = enrolled_phone("pin-without-contact");
    drop(phone);
    let state_path = phone_root.path().join(PAIRING_STATE_FILE);
    let mut stored: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).expect("read state")).expect("decode state");
    let coordinator = stored["coordinator"]
        .as_object_mut()
        .expect("stored coordinator");
    for field in ["lastEndpoint", "reportedEndpoints"] {
        assert!(coordinator.remove(field).is_some(), "{field}");
    }
    fs::write(
        &state_path,
        serde_json::to_vec(&stored).expect("encode state"),
    )
    .expect("write state");

    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("load a pin without contact fields");
    let pin = pin_of(&restarted);
    assert_eq!(pin.last_endpoint, None);
    assert!(pin.reported_endpoints.is_empty());
    assert_eq!(pin.current_endpoint(), invitation.endpoint);
}

#[test]
fn coordinator_contact_writes_only_on_change_and_only_for_the_current_pin() {
    let (phone_root, phone, invitation, _) = enrolled_phone("coordinator-contact");
    let state_path = phone_root.path().join(PAIRING_STATE_FILE);
    let fingerprint = invitation.coordinator_fingerprint.clone();
    assert_eq!(
        pin_of(&phone).last_endpoint.as_deref(),
        Some(invitation.endpoint.as_str()),
        "enrollment reached the invitation endpoint"
    );
    let reported = ["192.168.1.30:43821", "[fd00::30]:43821"];

    assert_eq!(
        phone.record_coordinator_contact("vault-1", &fingerprint, reported_contact(&reported)),
        Ok(true)
    );
    fs::remove_file(&state_path).expect("remove state to detect writes");
    assert_eq!(
        phone.record_coordinator_contact("vault-1", &fingerprint, reported_contact(&reported)),
        Ok(false)
    );
    assert_eq!(
        phone.record_coordinator_contact(
            "vault-1",
            &fingerprint,
            CoordinatorContact {
                last_endpoint: Some(invitation.endpoint.clone()),
                ..CoordinatorContact::default()
            }
        ),
        Ok(false)
    );
    for (vault_id, other_fingerprint) in [
        ("vault-2", fingerprint.clone()),
        ("vault-1", "c".repeat(64)),
    ] {
        assert_eq!(
            phone.record_coordinator_contact(
                vault_id,
                &other_fingerprint,
                reported_contact(&["10.0.0.9:43821"])
            ),
            Ok(false)
        );
    }
    assert!(!state_path.exists(), "an unchanged contact must not write");

    assert!(
        phone
            .record_coordinator_contact(
                "vault-1",
                &fingerprint,
                reported_contact(&["203.0.113.5:43821"])
            )
            .is_err(),
        "a public reported endpoint is refused"
    );
    assert!(
        phone
            .record_coordinator_contact(
                "vault-1",
                &fingerprint,
                CoordinatorContact {
                    last_endpoint: Some("8.8.8.8:43821".to_string()),
                    ..CoordinatorContact::default()
                }
            )
            .is_err(),
        "a public last endpoint is refused"
    );
    assert_eq!(
        phone.record_coordinator_contact(
            "vault-1",
            &fingerprint,
            CoordinatorContact {
                last_endpoint: Some("192.168.1.30:43821".to_string()),
                ..CoordinatorContact::default()
            }
        ),
        Ok(true)
    );

    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    let pin = pin_of(&restarted);
    assert_eq!(pin.current_endpoint(), "192.168.1.30:43821");
    assert_eq!(pin.reported_endpoints, reported);
    assert_eq!(pin.endpoint, invitation.endpoint);

    restarted.leave().expect("leave");
    assert_eq!(
        restarted.record_coordinator_contact("vault-1", &fingerprint, reported_contact(&reported)),
        Ok(false),
        "an exchange finishing after leaving never resurrects the pin"
    );
    assert!(restarted.coordinator_pin().expect("pin").is_none());
}

#[test]
fn re_enrolling_with_the_same_coordinator_keeps_its_reported_contact() {
    let (_phone_root, phone, invitation, certificate) = enrolled_phone("relink-contact");
    phone
        .record_coordinator_contact(
            "vault-1",
            &invitation.coordinator_fingerprint,
            reported_contact(&["192.168.1.30:43821"]),
        )
        .expect("record contact");
    let mut refreshed = invitation.clone();
    refreshed.endpoint = "192.168.1.40:43821".to_string();
    phone
        .record_coordinator(&refreshed, &certificate, None)
        .expect("relink");
    let pin = pin_of(&phone);
    assert_eq!(pin.endpoint, refreshed.endpoint);
    assert_eq!(pin.current_endpoint(), refreshed.endpoint);
    assert_eq!(pin.reported_endpoints, ["192.168.1.30:43821"]);
}

#[test]
fn stored_contact_fields_are_validated_on_load() {
    let (phone_root, phone, invitation, _) = enrolled_phone("stored-contact");
    phone
        .record_coordinator_contact(
            "vault-1",
            &invitation.coordinator_fingerprint,
            reported_contact(&["192.168.1.30:43821"]),
        )
        .expect("record contact");
    drop(phone);
    let state_path = phone_root.path().join(PAIRING_STATE_FILE);
    let original = fs::read(&state_path).expect("read state");
    for (field, value, expected) in [
        (
            "reportedEndpoints",
            serde_json::json!(["203.0.113.5:43821"]),
            "coordinator endpoint is refused",
        ),
        (
            "reportedEndpoints",
            serde_json::json!(vec![
                "192.168.1.30:43821";
                crate::protocol::MAX_COORDINATOR_ENDPOINTS + 1
            ]),
            "coordinator endpoint list is too large",
        ),
        (
            "lastEndpoint",
            serde_json::json!("8.8.8.8:43821"),
            "last coordinator endpoint is refused",
        ),
    ] {
        let mut stored: serde_json::Value =
            serde_json::from_slice(&original).expect("decode state");
        stored["coordinator"][field] = value;
        fs::write(
            &state_path,
            serde_json::to_vec(&stored).expect("encode state"),
        )
        .expect("write state");
        let error = PairingManager::default()
            .initialize(phone_root.path().to_path_buf())
            .expect_err("refuse invalid stored contact");
        assert!(error.contains(expected), "{field}: {error}");
    }
}

#[test]
fn several_peers_survive_restart_and_can_be_removed_individually() {
    let temporary = TestDirectory::new("several-peers");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = enroll_device(&manager, "Phone", 100);
    let laptop = enroll_device(&manager, "Laptop", 200);

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    let peers = restarted.enrolled_peers().expect("enrolled peers");
    let device_ids: BTreeSet<&str> = peers.iter().map(|peer| peer.device_id.as_str()).collect();
    assert_eq!(peers.len(), 2);
    assert_eq!(
        device_ids,
        BTreeSet::from([laptop.as_str(), phone.as_str()])
    );

    restarted.remove_device(&phone).expect("remove one peer");
    assert!(
        restarted
            .enrolled_peer(&phone)
            .expect("removed peer")
            .is_none()
    );
    assert!(
        restarted
            .enrolled_peer(&laptop)
            .expect("remaining peer")
            .is_some()
    );
}

#[test]
fn memberships_belong_to_their_vault_and_a_moved_device_replaces_its_old_one() {
    let temporary = TestDirectory::new("vault-scoped-peers");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = create_identity().expect("phone identity");
    let laptop = create_identity().expect("laptop identity");
    enroll_identity(&manager, "vault-old", &phone, "Phone", 100).expect("enroll phone");
    enroll_identity(&manager, "vault-old", &laptop, "Laptop", 200).expect("enroll laptop");

    assert!(
        manager
            .enrolled_peers_for("vault-new")
            .expect("new vault peers")
            .is_empty()
    );
    assert!(
        !manager
            .is_enrolled_for("vault-new")
            .expect("new vault enrollment")
    );
    assert_eq!(
        manager
            .enrolled_peers_for("vault-old")
            .expect("old vault peers")
            .len(),
        2
    );

    enroll_identity(&manager, "vault-new", &phone, "Phone", 300).expect("move phone");
    let new_vault_peers = manager
        .enrolled_peers_for("vault-new")
        .expect("new vault peers");
    assert_eq!(new_vault_peers.len(), 1);
    assert_eq!(new_vault_peers[0].device_id, phone.device_id);
    let old_vault_peers = manager
        .enrolled_peers_for("vault-old")
        .expect("old vault peers");
    assert_eq!(old_vault_peers.len(), 1);
    assert_eq!(old_vault_peers[0].device_id, laptop.device_id);
    let phone_certificate = decode_certificate(&phone.certificate).expect("phone certificate");
    assert!(
        !manager
            .is_revoked_certificate(Some(&phone_certificate))
            .expect("moved certificate")
    );
}

#[test]
fn memberships_in_two_vaults_survive_restart() {
    let temporary = TestDirectory::new("two-vault-peers");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = create_identity().expect("phone identity");
    let laptop = create_identity().expect("laptop identity");
    enroll_identity(&manager, "vault-old", &phone, "Phone", 100).expect("enroll phone");
    enroll_identity(&manager, "vault-new", &laptop, "Laptop", 200).expect("enroll laptop");

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart with memberships in two vaults");
    for (vault_id, device_id) in [
        ("vault-old", phone.device_id),
        ("vault-new", laptop.device_id),
    ] {
        let peers = restarted.enrolled_peers_for(vault_id).expect("vault peers");
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].device_id, device_id);
    }
}

#[test]
fn stored_limit_revokes_the_oldest_membership_of_another_vault_first() {
    let temporary = TestDirectory::new("membership-limit");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let identity = |_: usize| create_identity().expect("peer identity");
    let old_vault = (0..MAX_ENROLLED_PEERS).map(identity).collect::<Vec<_>>();
    for (index, peer) in old_vault.iter().enumerate() {
        enroll_identity(
            &manager,
            "vault-old",
            peer,
            "Phone",
            100 + index as i64 * 10,
        )
        .expect("fill old vault");
    }

    let first_new = identity(MAX_ENROLLED_PEERS);
    enroll_identity(&manager, "vault-new", &first_new, "Phone", 1_000).expect("enroll new");
    assert!(
        manager
            .enrolled_peer(&old_vault[0].device_id)
            .expect("evicted peer")
            .is_none()
    );
    assert!(
        manager
            .enrolled_peer(&old_vault[1].device_id)
            .expect("next oldest peer")
            .is_some()
    );
    let evicted_certificate =
        decode_certificate(&old_vault[0].certificate).expect("evicted certificate");
    assert!(
        manager
            .is_revoked_certificate(Some(&evicted_certificate))
            .expect("revoked certificate")
    );
    assert!(
        manager
            .revoked_device_ids("vault-old")
            .expect("revoked devices")
            .contains(&old_vault[0].device_id)
    );

    for index in MAX_ENROLLED_PEERS + 1..MAX_ENROLLED_PEERS * 2 {
        enroll_identity(
            &manager,
            "vault-new",
            &identity(index),
            "Phone",
            1_000 + index as i64,
        )
        .expect("replace old vault memberships");
    }
    assert!(
        manager
            .enrolled_peers_for("vault-old")
            .expect("old vault peers")
            .is_empty()
    );
    let error = enroll_identity(
        &manager,
        "vault-new",
        &identity(MAX_ENROLLED_PEERS * 2),
        "Phone",
        5_000,
    )
    .expect_err("full vault rejects another device");
    assert!(error.contains("one vault"), "{error}");
    assert_eq!(
        manager
            .enrolled_peers_for("vault-new")
            .expect("new vault peers")
            .len(),
        MAX_ENROLLED_PEERS
    );

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart at the stored limit");
    assert_eq!(
        restarted.enrolled_peers().expect("enrolled peers").len(),
        MAX_ENROLLED_PEERS
    );
}

#[test]
fn obsolete_pairing_schema_is_rejected_without_rewriting_state() {
    let temporary = TestDirectory::new("schema-one-migration");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = enroll_device(&manager, "Phone", 100);

    let state_path = temporary.path().join(PAIRING_STATE_FILE);
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).expect("read current pairing state"))
            .expect("decode current pairing state");
    let object = value.as_object_mut().expect("pairing state object");
    object.insert("schemaVersion".to_string(), serde_json::json!(1));
    let peers = object
        .remove("enrolledPeers")
        .expect("current enrolled peers")
        .as_object()
        .expect("enrolled peer map")
        .clone();
    object.insert(
        "enrolledPeer".to_string(),
        peers.get(&phone).expect("phone peer").clone(),
    );
    fs::write(
        &state_path,
        serde_json::to_vec_pretty(&value).expect("encode legacy state"),
    )
    .expect("write legacy state");

    let original = fs::read(&state_path).expect("read unsupported state");
    let manager = PairingManager::default();
    let error = manager
        .initialize(temporary.path().to_path_buf())
        .expect_err("reject obsolete pairing schema");
    assert_eq!(error, "pairing state schema version is unsupported");
    assert_eq!(
        fs::read(state_path).expect("read unchanged state"),
        original
    );
}

#[test]
fn expired_invitation_is_rejected() {
    let temporary = TestDirectory::new("expired");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let phone = create_identity().expect("phone identity");
    assert!(
        manager
            .enroll_peer(enrollment(&invitation, &phone), invitation.expires_at_ms,)
            .unwrap_err()
            .contains("expired")
    );
}

#[test]
fn leave_clears_the_peer_but_refuses_active_transfer_state() {
    let temporary = TestDirectory::new("leave");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let phone = create_identity().expect("phone identity");
    manager
        .enroll_peer(enrollment(&invitation, &phone), 101)
        .expect("enroll");
    let metadata = stage_outgoing_copy(&manager, "transfer-leave");
    manager
        .begin_outgoing_transfer(metadata, crate::protocol::unix_time_ms())
        .expect("offer outgoing copy");

    assert!(manager.leave().is_err());
    manager
        .release_outgoing_transfer("transfer-leave")
        .expect("release outgoing copy");
    manager.leave().expect("leave stable pairing");
    assert!(manager.enrolled_peers().expect("peer status").is_empty());
}

/// Activates a coordinator copy described by `acknowledgement` on `manager`.
fn activate_coordinator_copy(
    manager: &PairingManager,
    acknowledgement: PendingAcknowledgement,
) -> Result<(), String> {
    let transfer_id = acknowledgement.transfer_id.clone();
    manager.begin_activation(PendingActivation {
        acknowledgement,
        target: PathBuf::from("/vaults/Ganbaru"),
        staging: PathBuf::from("/vaults/.ganbaru.snapshot-transfer.staging"),
        from_coordinator: true,
    })?;
    manager.record_activation(&transfer_id)
}

#[test]
fn activation_acknowledgement_survives_restart() {
    let (temporary, manager, _, _) = enrolled_phone("pending-ack");
    let pending = PendingAcknowledgement {
        vault_id: "vault-1".to_string(),
        device_id: manager.device_id().expect("device id"),
        transfer_id: "transfer-1".to_string(),
    };
    activate_coordinator_copy(&manager, pending.clone()).expect("record activation");
    drop(manager);

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert!(restarted.replica_ready().expect("replica state"));
    assert_eq!(
        restarted
            .pending_acknowledgement()
            .expect("pending acknowledgement"),
        Some(pending)
    );
    restarted
        .clear_pending_acknowledgement("transfer-1")
        .expect("clear acknowledgement");
    assert_eq!(
        restarted
            .pending_acknowledgement()
            .expect("cleared acknowledgement"),
        None
    );
}

#[test]
fn outgoing_transfer_and_its_completion_survive_restart() {
    let temporary = TestDirectory::new("outgoing-restart");
    let manager = desktop_with_phone(temporary.path());
    let metadata = stage_outgoing_copy(&manager, "transfer-copy");
    let outgoing = manager
        .begin_outgoing_transfer(metadata.clone(), crate::protocol::unix_time_ms())
        .expect("offer outgoing copy");
    drop(manager);

    let restarted = desktop_manager(temporary.path());
    let now_ms = crate::protocol::unix_time_ms();
    assert_eq!(
        restarted
            .active_outgoing_transfer(now_ms)
            .expect("outgoing transfer"),
        Some(outgoing)
    );
    assert_eq!(
        restarted
            .outgoing_bundle("transfer-copy")
            .expect("served after restart")
            .metadata,
        metadata
    );
    let completed = PendingAcknowledgement {
        vault_id: metadata.vault_id,
        device_id: metadata.device_id,
        transfer_id: metadata.transfer_id,
    };
    restarted
        .complete_outgoing_activation(completed.clone())
        .expect("complete outgoing activation");
    assert!(restarted.outgoing_bundle("transfer-copy").is_err());
    assert!(!outgoing_archive(&restarted, "transfer-copy").exists());
    drop(restarted);

    let acknowledged = desktop_manager(temporary.path());
    assert_eq!(
        acknowledged
            .active_outgoing_transfer(now_ms)
            .expect("cleared outgoing"),
        None
    );
    assert_eq!(
        acknowledged
            .completed_activation()
            .expect("completed outgoing activation"),
        Some(completed)
    );
}

#[test]
fn enrollment_rejects_control_and_bidi_labels_without_spending_the_invitation() {
    let temporary = TestDirectory::new("label-rejection");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let phone = create_identity().expect("phone identity");
    for label in [
        "phone\u{0007}",
        "a\u{202E}b",
        "a\u{2066}b\u{2069}",
        "\u{200B}",
    ] {
        let error = manager
            .enroll_peer(
                Enrollment {
                    device_label: label,
                    ..enrollment(&invitation, &phone)
                },
                101,
            )
            .expect_err("label must be rejected");
        assert!(error.contains("device label"), "{label:?}: {error}");
    }
    let peer = manager
        .enroll_peer(
            Enrollment {
                device_label: "\u{1F469}\u{200D}\u{1F4BB} Phone",
                ..enrollment(&invitation, &phone)
            },
            102,
        )
        .expect("joiners stay valid and the invitation is still usable");
    assert_eq!(peer.device_label, "\u{1F469}\u{200D}\u{1F4BB} Phone");
}

#[test]
fn stored_invalid_labels_are_quarantined_on_load_and_keep_the_link() {
    let temporary = TestDirectory::new("label-quarantine");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = enroll_device(&manager, "Phone", 100);
    let laptop = enroll_device(&manager, "Laptop", 200);
    drop(manager);

    let state_path = temporary.path().join(PAIRING_STATE_FILE);
    let mut stored: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).expect("read state")).expect("decode state");
    stored["enrolledPeers"][&phone]["deviceLabel"] =
        serde_json::Value::from("Ph\u{202E}one\u{0007}");
    stored["enrolledPeers"][&laptop]["deviceLabel"] = serde_json::Value::from("\u{202E}\u{0007}");
    fs::write(
        &state_path,
        serde_json::to_vec(&stored).expect("encode state"),
    )
    .expect("write state");

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("an invalid stored label must not block startup");
    let labels: BTreeMap<String, String> = restarted
        .enrolled_peers_for("vault-1")
        .expect("enrolled peers")
        .into_iter()
        .map(|peer| (peer.device_id, peer.device_label))
        .collect();
    assert_eq!(labels.get(&phone).map(String::as_str), Some("Phone"));
    assert_eq!(
        labels.get(&laptop).map(String::as_str),
        Some(laptop.as_str())
    );
    let persisted = read_state(&state_path).expect("quarantined state is persisted");
    assert_eq!(persisted.enrolled_peers[&phone].device_label, "Phone");
}

#[test]
fn disabled_pairing_reports_why_instead_of_running() {
    let temporary = TestDirectory::new("pairing-disabled");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    manager
        .disable("decode pairing state: broken".to_string())
        .expect("disable");
    for error in [
        manager.identity().map(|_| ()).expect_err("identity"),
        manager
            .coordinator_pin()
            .map(|_| ())
            .expect_err("coordinator pin"),
        manager
            .enrolled_peers_for("vault-1")
            .map(|_| ())
            .expect_err("enrolled peers"),
    ] {
        assert_eq!(
            error,
            format!("{PAIRING_DISABLED_ERROR}: decode pairing state: broken")
        );
    }
    assert!(!manager.is_enrolled_for("vault-1").unwrap_or(false));
}

#[test]
fn enrollment_verification_persists_nothing_and_returns_the_code_the_device_shows() {
    let temporary = TestDirectory::new("verify-enrollment");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let create = |now_ms| {
        manager
            .create_invitation(
                "127.0.0.1:41000".parse().expect("endpoint"),
                "vault-1".to_string(),
                crate::protocol::test_compatibility(),
                now_ms,
            )
            .expect("invitation")
    };
    let invitation = create(100);
    let phone = create_identity().expect("phone identity");
    let intruder = create_identity().expect("intruder identity");
    let phone_certificate = decode_certificate(&phone.certificate).expect("phone certificate");
    let intruder_certificate =
        decode_certificate(&intruder.certificate).expect("intruder certificate");

    let code = manager
        .verify_enrollment(&enrollment(&invitation, &phone), 101)
        .expect("verify phone");
    assert_eq!(
        code,
        enrollment_code(&invitation, phone_certificate.as_ref())
    );
    assert_ne!(
        code,
        enrollment_code(&invitation, intruder_certificate.as_ref())
    );
    assert!(manager.enrolled_peers().expect("peers").is_empty());
    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert!(
        restarted
            .enrolled_peers()
            .expect("restarted peers")
            .is_empty()
    );

    let mut wrong_secret = enrollment(&invitation, &phone);
    wrong_secret.secret = "wrong";
    assert!(
        manager
            .verify_enrollment(&wrong_secret, 101)
            .unwrap_err()
            .contains("credentials")
    );

    let replacement = create(200);
    assert_ne!(
        enrollment_code(&replacement, phone_certificate.as_ref()),
        code
    );
    assert!(
        manager
            .verify_enrollment(&enrollment(&invitation, &phone), 201)
            .unwrap_err()
            .contains("unknown")
    );
    manager
        .enroll_peer(enrollment(&replacement, &phone), 202)
        .expect("approved enrollment");
    assert_eq!(manager.enrolled_peers().expect("peers").len(), 1);
}

#[test]
fn a_discarded_invitation_cannot_be_verified_or_enrolled() {
    let temporary = TestDirectory::new("discard-invitation");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let invitation = manager
        .create_invitation(
            "127.0.0.1:41000".parse().expect("endpoint"),
            "vault-1".to_string(),
            crate::protocol::test_compatibility(),
            100,
        )
        .expect("invitation");
    let phone = create_identity().expect("phone identity");
    manager
        .discard_invitation(&invitation.invitation_id)
        .expect("discard");
    assert!(
        manager
            .verify_enrollment(&enrollment(&invitation, &phone), 101)
            .is_err()
    );
    assert!(
        manager
            .enroll_peer(enrollment(&invitation, &phone), 101)
            .is_err()
    );
    assert!(manager.enrolled_peers().expect("peers").is_empty());
}

/// In-memory stand-in for the operating-system keyring.
#[derive(Default)]
struct MemoryKeyStore {
    keys: Mutex<BTreeMap<String, Vec<u8>>>,
    refuse_writes: bool,
    fail_reads: bool,
    reads: std::sync::atomic::AtomicUsize,
}

impl MemoryKeyStore {
    fn key(&self, device_id: &str) -> Option<Vec<u8>> {
        self.keys.lock().expect("keys").get(device_id).cloned()
    }

    fn forget(&self, device_id: &str) {
        self.keys.lock().expect("keys").remove(device_id);
    }
}

impl IdentityKeyStore for MemoryKeyStore {
    fn read(&self, device_id: &str) -> Result<Option<Vec<u8>>, String> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.fail_reads {
            return Err("keyring is locked".to_string());
        }
        Ok(self.key(device_id))
    }

    fn write(&self, device_id: &str, pkcs8: &[u8]) -> Result<(), String> {
        if self.refuse_writes {
            return Err("no keyring service".to_string());
        }
        self.keys
            .lock()
            .expect("keys")
            .insert(device_id.to_string(), pkcs8.to_vec());
        Ok(())
    }

    fn remove(&self, device_id: &str) -> Result<(), String> {
        self.forget(device_id);
        Ok(())
    }
}

/// A guard that releases every identity, as on a device whose vaults hold nothing under it.
fn releases_identity() -> IdentityReplacementGuard {
    Arc::new(|_| Ok(()))
}

fn manager_with_store(root: &Path, store: &Arc<MemoryKeyStore>) -> PairingManager {
    manager_with_guard(root, store, Some(releases_identity()))
}

fn manager_with_guard(
    root: &Path,
    store: &Arc<MemoryKeyStore>,
    guard: Option<IdentityReplacementGuard>,
) -> PairingManager {
    let manager = PairingManager::default();
    manager
        .set_identity_key_store(store.clone())
        .expect("key store");
    if let Some(guard) = guard {
        manager
            .set_identity_replacement_guard(guard)
            .expect("replacement guard");
    }
    manager.initialize(root.to_path_buf()).expect("initialize");
    manager
}

#[test]
fn a_lost_identity_is_kept_unless_the_guard_releases_it() {
    let temporary = TestDirectory::new("replacement-guard");
    let store = Arc::new(MemoryKeyStore::default());
    let manager = manager_with_store(temporary.path(), &store);
    let (lost_id, _) = manager.identity().expect("identity");
    assert!(!manager.identity_lost().expect("lost"));

    // A guard that is asked although the key is there would refuse it.
    let refuses: IdentityReplacementGuard = Arc::new(|_| Err("a space is shared".to_string()));
    let healthy = manager_with_guard(temporary.path(), &store, Some(refuses.clone()));
    assert!(!healthy.identity_lost().expect("lost"));

    store.forget(&lost_id);
    let before = state_text(temporary.path());
    for guard in [None, Some(refuses)] {
        let kept = manager_with_guard(temporary.path(), &store, guard);
        assert!(kept.identity_lost().expect("lost"));
        assert_eq!(kept.device_id().expect("device id"), lost_id);
        assert_eq!(
            kept.identity().map(|_| ()).unwrap_err(),
            DEVICE_KEY_MISSING_ERROR
        );
        assert_eq!(state_text(temporary.path()), before);
    }

    let asked = Arc::new(Mutex::new(Vec::new()));
    let record = asked.clone();
    let released = manager_with_guard(
        temporary.path(),
        &store,
        Some(Arc::new(move |device_id: &str| {
            record.lock().expect("asked").push(device_id.to_string());
            Ok(())
        })),
    );
    assert_eq!(
        *asked.lock().expect("asked"),
        std::slice::from_ref(&lost_id)
    );
    assert!(!released.identity_lost().expect("lost"));
    assert_ne!(released.device_id().expect("device id"), lost_id);
}

#[test]
fn saving_the_state_never_lets_another_caller_mint_an_identity() {
    let temporary = TestDirectory::new("state-file-race");
    let manager = PairingManager::default();
    let device_id = manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let root = temporary.path().to_path_buf();
    let expected = device_id.clone();
    let reader = std::thread::spawn(move || {
        for _ in 0..200 {
            assert_eq!(ensure_device_identity(&root).expect("identity"), expected);
        }
    });
    for _ in 0..50 {
        let inner = manager.lock().expect("state");
        persist_initialized_state(&inner).expect("persist");
    }
    reader.join().expect("every read saw the one identity");
    assert_eq!(manager.device_id().expect("device id"), device_id);
}

fn state_text(root: &Path) -> String {
    fs::read_to_string(root.join(PAIRING_STATE_FILE)).expect("pairing state")
}

fn private_key_bytes(identity: &TlsIdentity) -> Vec<u8> {
    identity.private_key.secret_der().to_vec()
}

#[test]
fn tls_key_moves_into_the_key_store_and_leaves_the_state_file() {
    let temporary = TestDirectory::new("key-store-move");
    let store = Arc::new(MemoryKeyStore::default());
    let manager = manager_with_store(temporary.path(), &store);

    let device_id = manager.device_id().expect("device id");
    assert_eq!(
        store.reads.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "reading the device ID never reaches the key store"
    );

    let (_, identity) = manager.identity().expect("identity");
    let key = private_key_bytes(&identity);
    KeyPair::try_from(key.as_slice()).expect("stored key is a usable PKCS#8 key");
    assert_eq!(store.key(&device_id).as_deref(), Some(key.as_slice()));
    assert!(!state_text(temporary.path()).contains("privateKey"));

    let restarted = manager_with_store(temporary.path(), &store);
    let (_, reloaded) = restarted.identity().expect("reloaded identity");
    assert_eq!(private_key_bytes(&reloaded), key);
    assert_eq!(reloaded.certificate, identity.certificate);

    let reads = store.reads.load(std::sync::atomic::Ordering::SeqCst);
    restarted.identity().expect("cached identity");
    assert_eq!(
        store.reads.load(std::sync::atomic::Ordering::SeqCst),
        reads,
        "a loaded key is reused without another key store read"
    );
}

#[test]
fn tls_key_stays_in_the_state_file_when_the_key_store_refuses_it() {
    let temporary = TestDirectory::new("key-store-refused");
    let store = Arc::new(MemoryKeyStore {
        refuse_writes: true,
        ..MemoryKeyStore::default()
    });
    let manager = manager_with_store(temporary.path(), &store);

    let (_, identity) = manager.identity().expect("identity from the state file");
    assert!(
        store
            .key(&manager.device_id().expect("device id"))
            .is_none()
    );
    assert!(state_text(temporary.path()).contains("privateKey"));

    let without_store = PairingManager::default();
    without_store
        .initialize(temporary.path().to_path_buf())
        .expect("initialize without a key store");
    let (_, reloaded) = without_store.identity().expect("identity");
    assert_eq!(private_key_bytes(&reloaded), private_key_bytes(&identity));
}

#[test]
fn a_lost_tls_key_blocks_an_enrolled_device_until_it_leaves() {
    let temporary = TestDirectory::new("key-store-lost");
    let store = Arc::new(MemoryKeyStore::default());
    let manager = manager_with_store(temporary.path(), &store);
    enroll_device(&manager, "Phone", 100);
    let (lost_id, original) = manager.identity().expect("identity");
    store.forget(&lost_id);

    let restarted = manager_with_store(temporary.path(), &store);
    assert_eq!(
        restarted.identity().map(|_| ()).unwrap_err(),
        DEVICE_KEY_MISSING_ERROR
    );
    assert_eq!(restarted.enrolled_peers().expect("enrolled peers").len(), 1);
    assert!(!state_text(temporary.path()).contains("privateKey"));

    restarted.leave().expect("leave");
    assert_eq!(
        restarted.identity().map(|_| ()).unwrap_err(),
        DEVICE_KEY_MISSING_ERROR,
        "the id never changes while the app runs"
    );
    assert_eq!(restarted.device_id().expect("device id"), lost_id);

    let restarted = manager_with_store(temporary.path(), &store);
    let (replaced_id, replaced) = restarted.identity().expect("fresh identity");
    assert_ne!(replaced_id, lost_id);
    assert_ne!(replaced.certificate, original.certificate);
    assert_eq!(
        store.key(&replaced_id).as_deref(),
        Some(private_key_bytes(&replaced).as_slice())
    );
}

#[test]
fn a_device_that_left_for_lost_key_protection_keeps_the_reason_until_it_enrolls_again() {
    use crate::key_wrap::{
        KeyWrapper, ProtectedIdentityKeyStore, TestKeyWrapper, network_key_alias,
    };
    let (phone_root, phone, invitation, certificate) = enrolled_phone("protection-lost");
    let wrapper = Arc::new(TestKeyWrapper::default());
    let keys = phone_root.path().join("network-keys");
    phone
        .set_identity_key_store(Arc::new(ProtectedIdentityKeyStore::new(
            keys.clone(),
            wrapper.clone(),
        )))
        .expect("key store");
    let (device_id, original) = phone.identity().expect("identity");
    assert!(!state_text(phone_root.path()).contains("privateKey"));
    assert!(phone.has_enrollments().expect("enrollments"));

    phone
        .leave_for(RemovalReason::KeyProtectionLost)
        .expect("leave");
    wrapper
        .forget(&network_key_alias(&device_id))
        .expect("forget");
    crate::key_wrap::remove_key_file(
        &ProtectedIdentityKeyStore::new(keys.clone(), wrapper.clone()).path(&device_id),
    )
    .expect("remove key");
    phone
        .forget_cached_identity_key()
        .expect("forget cached key");
    assert!(!phone.has_enrollments().expect("enrollments"));

    let restarted = PairingManager::default();
    restarted
        .set_identity_key_store(Arc::new(ProtectedIdentityKeyStore::new(
            keys,
            wrapper.clone(),
        )))
        .expect("key store");
    restarted
        .set_identity_replacement_guard(releases_identity())
        .expect("replacement guard");
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    assert_eq!(
        restarted.removal_reason().expect("reason"),
        Some(RemovalReason::KeyProtectionLost)
    );
    let (replaced_id, replaced) = restarted.identity().expect("fresh identity");
    assert_ne!(replaced_id, device_id);
    assert_ne!(replaced.certificate, original.certificate);

    restarted
        .record_coordinator(&invitation, &certificate, None)
        .expect("enroll again");
    assert_eq!(restarted.removal_reason().expect("reason"), None);
}

#[test]
fn an_unenrolled_device_whose_sealed_key_is_lost_gets_a_fresh_identity() {
    use crate::key_wrap::{
        KeyWrapper, ProtectedIdentityKeyStore, TestKeyWrapper, network_key_alias,
    };
    let temporary = TestDirectory::new("protection-lost-unenrolled");
    let wrapper = Arc::new(TestKeyWrapper::default());
    let keys = temporary.path().join("network-keys");
    let open = || {
        let manager = PairingManager::default();
        manager
            .set_identity_key_store(Arc::new(ProtectedIdentityKeyStore::new(
                keys.clone(),
                wrapper.clone(),
            )))
            .expect("key store");
        manager
            .set_identity_replacement_guard(releases_identity())
            .expect("replacement guard");
        manager
            .initialize(temporary.path().to_path_buf())
            .expect("initialize");
        manager
    };
    let (device_id, original) = open().identity().expect("identity");
    wrapper
        .forget(&network_key_alias(&device_id))
        .expect("forget");

    let restarted = open();
    assert!(!restarted.has_enrollments().expect("enrollments"));
    let started_id = restarted.device_id().expect("device id");
    assert_ne!(started_id, device_id, "the new id is settled at startup");
    let (replaced_id, replaced) = restarted.identity().expect("fresh identity");
    assert_ne!(replaced.certificate, original.certificate);
    assert_eq!(replaced_id, started_id);
    let (reopened_id, reopened) = open().identity().expect("reopened identity");
    assert_eq!(reopened.certificate, replaced.certificate);
    assert_eq!(reopened_id, replaced_id);
}

#[test]
fn an_enrolled_device_whose_sealed_key_is_lost_keeps_its_identity_until_it_leaves() {
    use crate::key_wrap::{
        KeyWrapper, ProtectedIdentityKeyStore, TestKeyWrapper, network_key_alias,
    };
    let (phone_root, phone, _, _) = enrolled_phone("protection-lost-enrolled");
    let wrapper = Arc::new(TestKeyWrapper::default());
    let keys = phone_root.path().join("network-keys");
    phone
        .set_identity_key_store(Arc::new(ProtectedIdentityKeyStore::new(
            keys.clone(),
            wrapper.clone(),
        )))
        .expect("key store");
    let (device_id, _) = phone.identity().expect("identity");
    let before = state_text(phone_root.path());
    wrapper
        .forget(&network_key_alias(&device_id))
        .expect("forget");

    let restarted = PairingManager::default();
    restarted
        .set_identity_key_store(Arc::new(ProtectedIdentityKeyStore::new(keys, wrapper)))
        .expect("key store");
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    let error = restarted.identity().map(|_| ()).unwrap_err();
    assert_eq!(error, DEVICE_KEY_MISSING_ERROR);
    assert_eq!(state_text(phone_root.path()), before);
}

#[test]
fn an_unreadable_key_store_reports_the_failure_without_replacing_the_identity() {
    let temporary = TestDirectory::new("key-store-unreadable");
    let store = Arc::new(MemoryKeyStore::default());
    let manager = manager_with_store(temporary.path(), &store);
    let (_, original) = manager.identity().expect("identity");
    let before = state_text(temporary.path());

    let locked = Arc::new(MemoryKeyStore {
        fail_reads: true,
        ..MemoryKeyStore::default()
    });
    let restarted = manager_with_store(temporary.path(), &locked);
    let error = restarted.identity().map(|_| ()).unwrap_err();
    assert!(error.starts_with(DEVICE_KEY_UNAVAILABLE_ERROR), "{error}");
    assert_eq!(state_text(temporary.path()), before);

    let unlocked = manager_with_store(temporary.path(), &store);
    let (_, reloaded) = unlocked.identity().expect("identity after unlock");
    assert_eq!(reloaded.certificate, original.certificate);
}

#[test]
fn stored_identity_keeps_the_private_key_out_of_debug_output() {
    let identity = StoredIdentity {
        device_id: "device-desktop".to_string(),
        certificate: "certificate-b64".to_string(),
        private_key: Some("pkcs8-private-key-b64".to_string()),
    };
    let output = format!("{identity:?}");
    assert!(!output.contains("pkcs8-private-key-b64"), "{output}");
    assert!(
        output.contains("certificate-b64") && output.contains("[REDACTED]"),
        "{output}"
    );
    let serialized = serde_json::to_value(&identity).expect("serialize identity");
    assert_eq!(serialized["privateKey"], "pkcs8-private-key-b64");
}

#[cfg(unix)]
#[test]
fn snapshot_staging_is_private_even_when_it_already_exists() {
    use std::os::unix::fs::PermissionsExt;
    let temporary = TestDirectory::new("private-staging");
    let staging = temporary.path().join(STAGING_DIRECTORY);
    std::fs::create_dir_all(&staging).expect("existing staging");
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))
        .expect("widen staging");
    PairingManager::default()
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let mode = std::fs::metadata(&staging)
        .expect("staging metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn device_certificate_subject_names_no_device() {
    let root = TestDirectory::new("certificate-subject");
    let manager = PairingManager::default();
    manager
        .initialize(root.path().to_path_buf())
        .expect("initialize device");
    let (device_id, identity) = manager.identity().expect("device identity");
    let certificate = identity.certificate.as_ref();

    assert_eq!(
        device_id,
        device_id_of(certificate).expect("derived device id")
    );
    assert!(
        !certificate
            .windows(device_id.len())
            .any(|window| window == device_id.as_bytes()),
        "certificate should not carry the device ID"
    );
    assert!(
        certificate
            .windows(DEVICE_CERTIFICATE_NAME.len())
            .any(|window| window == DEVICE_CERTIFICATE_NAME.as_bytes()),
        "certificate subject should carry the shared device name"
    );
    assert!(
        !certificate
            .windows(b"rcgen self signed cert".len())
            .any(|window| window == b"rcgen self signed cert"),
        "certificate should not keep the generator's default subject"
    );
}

fn pinned_charter(
    vault_id: &str,
    anchor_device_id: &str,
    certificate: &[u8],
    person: &ganbaru_contacts::PersonKeyPair,
) -> PinnedCharter {
    let admin = ganbaru_sync_contracts::AdminKeyPair::from_seed(&[5; 32]).expect("admin");
    let charter = ganbaru_sync_contracts::sign_charter(
        &ganbaru_sync_contracts::Charter {
            space: ganbaru_sync_contracts::SpaceId::personal(vault_id),
            founder: person.public_key(),
            kind: ganbaru_sync_contracts::SpaceKind::Personal,
            anchor_device_id: anchor_device_id.to_string(),
            anchor_device_key: ganbaru_sync_contracts::DevicePublicKey::from_bytes([3; 32]),
            anchor_tls_fingerprint: Sha256::digest(certificate).into(),
            anchor_admin_key: admin.public_key(),
            recovery_admin_key: admin.public_key(),
            discovery_key: [7; 32],
            created_at_ms: 1,
        },
        person,
    )
    .expect("sign charter");
    PinnedCharter {
        charter: crate::protocol::encode_sync_charter(&charter),
        person_key: person.public_key().to_text(),
    }
}

#[test]
fn pairing_pins_a_signed_charter_of_the_vault_whichever_device_founded_it() {
    let (phone_root, phone, invitation, certificate) = enrolled_phone("pin-charter");
    let person = ganbaru_contacts::PersonKeyPair::from_seed(&[8; 32]).expect("person");
    assert_eq!(pin_of(&phone).charter, None);

    for foreign in [
        pinned_charter("vault-2", "device-desktop", &certificate, &person),
        PinnedCharter {
            person_key: ganbaru_contacts::PersonKeyPair::from_seed(&[9; 32])
                .expect("other person")
                .public_key()
                .to_text(),
            ..pinned_charter("vault-1", "device-desktop", &certificate, &person)
        },
    ] {
        assert!(
            phone
                .record_enrolled(&invitation, &certificate, None, Some(foreign.clone()))
                .is_err(),
            "{foreign:?}"
        );
    }
    assert_eq!(
        pin_of(&phone).charter,
        None,
        "a refused charter keeps the pin"
    );

    // A charter founded by another device: the coordinator presents it after the anchor or
    // the vault moved, and the log it starts names the current anchor.
    let founded_elsewhere = pinned_charter(
        "vault-1",
        "device-other",
        b"another coordinator certificate",
        &person,
    );
    phone
        .record_enrolled(
            &invitation,
            &certificate,
            None,
            Some(founded_elsewhere.clone()),
        )
        .expect("pin a charter founded elsewhere");
    assert_eq!(pin_of(&phone).charter, Some(founded_elsewhere));

    let charter = pinned_charter("vault-1", "device-desktop", &certificate, &person);
    phone
        .record_enrolled(&invitation, &certificate, None, Some(charter.clone()))
        .expect("pin the charter");
    drop(phone);
    let reloaded = PairingManager::default();
    reloaded
        .initialize(phone_root.path().to_path_buf())
        .expect("reload phone");
    assert_eq!(pin_of(&reloaded).charter, Some(charter));
}

#[test]
fn only_enrolled_desktops_keep_the_admin_key_they_send_across_restarts() {
    let temporary = TestDirectory::new("admin-key");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let admin_key = crate::protocol::encode_sync_admin_key(
        &ganbaru_sync_contracts::AdminKeyPair::from_seed(&[4; 32])
            .expect("admin key")
            .public_key(),
    );
    let enroll = |identity: &StoredIdentity, device_kind: DeviceKind, admin: &str| {
        let invitation = manager
            .create_invitation(
                "127.0.0.1:41000".parse().expect("endpoint"),
                "vault-1".to_string(),
                crate::protocol::test_compatibility(),
                100,
            )
            .expect("invitation");
        manager.enroll_peer(
            Enrollment {
                device_kind,
                sync_admin_key: Some(admin),
                ..enrollment(&invitation, identity)
            },
            101,
        )
    };
    let phone = create_identity().expect("phone identity");
    let laptop = create_identity().expect("laptop identity");
    let other = create_identity().expect("other identity");
    enroll(&phone, DeviceKind::Phone, &admin_key).expect("enroll phone");
    enroll(&laptop, DeviceKind::Computer, &admin_key).expect("enroll laptop");
    assert!(
        enroll(&other, DeviceKind::Computer, "not-a-key").is_err(),
        "a malformed admin key refuses the enrollment"
    );

    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    let mut keys: Vec<(String, Option<String>)> = restarted
        .enrolled_peers()
        .expect("enrolled devices")
        .into_iter()
        .map(|peer| (peer.device_id, peer.sync_admin_key))
        .collect();
    keys.sort();
    let mut expected = vec![(laptop.device_id, Some(admin_key)), (phone.device_id, None)];
    expected.sort();
    assert_eq!(keys, expected);
}

#[test]
fn device_certificates_name_no_device() {
    let identity = create_identity().expect("phone identity");
    let der = base64::engine::general_purpose::STANDARD
        .decode(&identity.certificate)
        .expect("certificate encoding");
    let contains = |needle: &[u8]| der.windows(needle.len()).any(|window| window == needle);
    assert!(!contains(identity.device_id.as_bytes()));
    assert!(contains(DEVICE_CERTIFICATE_NAME.as_bytes()));
    assert_eq!(
        identity.device_id,
        device_id_of(&der).expect("derived device id")
    );
}

#[test]
fn a_revoked_member_needs_a_new_copy_when_it_links_again() {
    let (phone_root, phone, invitation, certificate) = enrolled_phone("revoked-copy");
    let pending = PendingAcknowledgement {
        vault_id: "vault-1".to_string(),
        device_id: phone.device_id().expect("device id"),
        transfer_id: "transfer-1".to_string(),
    };
    activate_coordinator_copy(&phone, pending).expect("activate copy");
    phone
        .clear_pending_acknowledgement("transfer-1")
        .expect("acknowledge copy");
    assert!(phone.replica_ready().expect("ready"));

    phone
        .accept_coordinator_revocation(&pin_of(&phone))
        .expect("revocation");
    assert!(phone.revoked_by_coordinator().expect("revoked"));
    assert!(!phone.replica_ready().expect("copy readiness"));

    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    assert!(!restarted.replica_ready().expect("copy readiness"));
    restarted
        .record_coordinator(&invitation, &certificate, None)
        .expect("enroll again");
    assert!(!restarted.revoked_by_coordinator().expect("revoked"));
    assert!(!restarted.replica_ready().expect("copy readiness"));
}

#[test]
fn enrolling_a_device_ends_an_earlier_leave_or_revocation() {
    let (phone_root, phone, _, _) = enrolled_phone("coordinator-after-revocation");
    phone
        .accept_coordinator_revocation(&pin_of(&phone))
        .expect("revocation");
    enroll_device(&phone, "Tablet", 500);
    assert!(!phone.revoked_by_coordinator().expect("revoked"));
    assert!(phone.is_enrolled_for("vault-1").expect("enrolled"));
    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    assert!(!restarted.revoked_by_coordinator().expect("revoked"));

    let temporary = TestDirectory::new("coordinator-after-leave");
    let desktop = PairingManager::default();
    desktop
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    desktop
        .leave_for(RemovalReason::KeyProtectionLost)
        .expect("leave");
    enroll_device(&desktop, "Tablet", 500);
    assert_eq!(desktop.removal_reason().expect("reason"), None);
}

#[test]
fn a_device_enrolled_with_a_coordinator_cannot_enroll_devices_of_its_own() {
    let (phone_root, phone, _, _) = enrolled_phone("member-enrolls");
    let tablet = create_identity().expect("tablet identity");
    let refused = enroll_identity(&phone, "vault-1", &tablet, "Tablet", 500).unwrap_err();
    assert!(refused.contains("enrolled with a coordinator"), "{refused}");
    assert!(phone.enrolled_peers().expect("peers").is_empty());
    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart keeps a loadable state");
}

/// Rewrites the stored state of `root` with `edit`, then expects loading it to fail on
/// `expected` and leave the file unchanged.
fn assert_stored_state_refused(
    root: &Path,
    edit: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
    expected: &str,
) {
    let state_path = root.join(PAIRING_STATE_FILE);
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&state_path).expect("read pairing state"))
            .expect("decode pairing state");
    edit(value.as_object_mut().expect("pairing state object"));
    let written = serde_json::to_vec_pretty(&value).expect("encode state");
    fs::write(&state_path, &written).expect("write contradictory state");
    let error = PairingManager::default()
        .initialize(root.to_path_buf())
        .expect_err("refuse contradictory state");
    assert!(error.contains(expected), "{error}");
    assert_eq!(fs::read(&state_path).expect("unchanged state"), written);
}

/// A test label, an edit of the stored state, and the refusal it must cause.
type StateCase = (
    &'static str,
    fn(&mut serde_json::Map<String, serde_json::Value>),
    &'static str,
);

fn acknowledgement_json(transfer_id: &str) -> serde_json::Value {
    serde_json::json!({
        "vaultId": "vault-1",
        "deviceId": "device-phone",
        "transferId": transfer_id,
    })
}

fn activation_json(target: &str) -> serde_json::Value {
    serde_json::json!({
        "activation": {
            "acknowledgement": acknowledgement_json("transfer-2"),
            "target": target,
            "staging": "/vaults/.ganbaru.snapshot-transfer-2.staging",
            "fromCoordinator": true,
        },
        "wasReady": false,
    })
}

#[test]
fn an_interrupted_activation_survives_restart_and_returns_to_its_readiness() {
    let (phone_root, phone, _, _) = enrolled_phone("activating");
    let activation = PendingActivation {
        acknowledgement: PendingAcknowledgement {
            vault_id: "vault-1".to_string(),
            device_id: phone.device_id().expect("device id"),
            transfer_id: "transfer-2".to_string(),
        },
        target: PathBuf::from("/vaults/Ganbaru"),
        staging: PathBuf::from("/vaults/.ganbaru.snapshot-transfer-2.staging"),
        from_coordinator: false,
    };
    phone.begin_activation(activation.clone()).expect("begin");
    assert!(phone.begin_activation(activation.clone()).is_err());
    drop(phone);

    let restarted = PairingManager::default();
    restarted
        .initialize(phone_root.path().to_path_buf())
        .expect("restart");
    assert_eq!(
        restarted.pending_activation().expect("activation"),
        Some(activation.clone())
    );
    assert!(!restarted.replica_ready().expect("ready"));
    assert!(restarted.abandon_activation("transfer-9").is_err());
    restarted.abandon_activation("transfer-2").expect("abandon");
    assert!(!restarted.replica_ready().expect("ready"));
    assert_eq!(restarted.pending_activation().expect("activation"), None);

    restarted.begin_activation(activation).expect("begin again");
    restarted.record_activation("transfer-2").expect("activate");
    assert!(restarted.replica_ready().expect("ready"));
    assert_eq!(
        restarted.pending_acknowledgement().expect("pending"),
        None,
        "a member copy is settled without a retried acknowledgement"
    );
}

#[test]
fn stored_member_states_that_no_role_holds_are_refused() {
    let cases: [StateCase; 10] = [
        (
            "revoked-pin",
            |state| {
                state.insert("revokedByCoordinator".to_string(), true.into());
            },
            "also recorded as revoked",
        ),
        (
            "reason-pin",
            |state| {
                state.insert("removalReason".to_string(), "keyProtectionLost".into());
            },
            "removal reason",
        ),
        (
            "ack-without-copy",
            |state| {
                state.insert(
                    "pendingAcknowledgement".to_string(),
                    acknowledgement_json("transfer-1"),
                );
            },
            "without a vault copy",
        ),
        (
            "member-serves",
            |state| {
                state.insert(
                    "completedActivation".to_string(),
                    acknowledgement_json("transfer-1"),
                );
            },
            "member serves",
        ),
        (
            "copy-without-pin",
            |state| {
                state.insert("coordinator".to_string(), serde_json::Value::Null);
                state.insert("replicaReady".to_string(), true.into());
            },
            "without a coordinator",
        ),
        (
            "activating-while-ready",
            |state| {
                state.insert("replicaReady".to_string(), true.into());
                state.insert("activation".to_string(), activation_json("/vaults/Ganbaru"));
            },
            "ready while it is being activated",
        ),
        (
            "activating-with-ack",
            |state| {
                state.insert(
                    "pendingAcknowledgement".to_string(),
                    acknowledgement_json("transfer-1"),
                );
                state.insert("activation".to_string(), activation_json("/vaults/Ganbaru"));
            },
            "while another copy is being activated",
        ),
        (
            "activating-without-pin",
            |state| {
                state.insert("coordinator".to_string(), serde_json::Value::Null);
                state.insert("activation".to_string(), activation_json("/vaults/Ganbaru"));
            },
            "without a coordinator",
        ),
        (
            "activating-relative",
            |state| {
                let mut activation = activation_json("Ganbaru");
                activation["activation"]["acknowledgement"]["deviceId"] =
                    state["identity"]["deviceId"].clone();
                state.insert("activation".to_string(), activation);
            },
            "folders are inconsistent",
        ),
        (
            "activating-unknown",
            |state| {
                let mut activation = activation_json("/vaults/Ganbaru");
                activation["extra"] = true.into();
                state.insert("activation".to_string(), activation);
            },
            "unknown field",
        ),
    ];
    for (label, edit, expected) in cases {
        let (root, _, _, _) = enrolled_phone(label);
        assert_stored_state_refused(root.path(), edit, expected);
    }
}

#[test]
fn stored_coordinator_states_that_no_role_holds_are_refused() {
    let cases: [StateCase; 3] = [
        (
            "revoked-with-peers",
            |state| {
                state.insert("revokedByCoordinator".to_string(), true.into());
            },
            "revoked device stores enrolled devices",
        ),
        (
            "reason-with-peers",
            |state| {
                state.insert("removalReason".to_string(), "keyProtectionLost".into());
            },
            "removal reason",
        ),
        (
            "served-without-peers",
            |state| {
                state.insert("enrolledPeers".to_string(), serde_json::json!({}));
                state.insert(
                    "completedActivation".to_string(),
                    acknowledgement_json("transfer-1"),
                );
            },
            "without enrolled devices",
        ),
    ];
    for (label, edit, expected) in cases {
        let temporary = TestDirectory::new(label);
        let manager = PairingManager::default();
        manager
            .initialize(temporary.path().to_path_buf())
            .expect("initialize");
        enroll_device(&manager, "Phone", 100);
        assert_stored_state_refused(temporary.path(), edit, expected);
    }
}

#[test]
fn every_role_round_trips_through_the_stored_state() {
    let (phone_root, phone, _, _) = enrolled_phone("round-trip");
    let restart = |root: &Path| {
        let manager = PairingManager::default();
        manager.initialize(root.to_path_buf()).expect("restart");
        manager
    };
    activate_coordinator_copy(
        &phone,
        PendingAcknowledgement {
            vault_id: "vault-1".to_string(),
            device_id: phone.device_id().expect("device id"),
            transfer_id: "transfer-1".to_string(),
        },
    )
    .expect("activate");
    let restarted = restart(phone_root.path());
    assert!(restarted.replica_ready().expect("ready"));
    assert!(restarted.has_pending_transfer().expect("pending"));
    restarted
        .clear_pending_acknowledgement("transfer-1")
        .expect("acknowledge");
    restarted
        .accept_coordinator_revocation(&pin_of(&restarted))
        .expect("revoke");
    let revoked = restart(phone_root.path());
    assert!(revoked.revoked_by_coordinator().expect("revoked"));
    assert!(!revoked.has_enrollments().expect("enrollments"));
    revoked
        .leave_for(RemovalReason::KeyProtectionLost)
        .expect("leave");
    let unenrolled = restart(phone_root.path());
    assert!(!unenrolled.revoked_by_coordinator().expect("revoked"));
    assert_eq!(
        unenrolled.removal_reason().expect("reason"),
        Some(RemovalReason::KeyProtectionLost)
    );
}

#[test]
fn removing_the_last_device_ends_the_coordinator_role() {
    let temporary = TestDirectory::new("last-device");
    let manager = PairingManager::default();
    manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    let phone = enroll_device(&manager, "Phone", 100);
    manager
        .complete_outgoing_activation(PendingAcknowledgement {
            vault_id: "vault-1".to_string(),
            device_id: phone.clone(),
            transfer_id: "transfer-1".to_string(),
        })
        .expect("complete");
    manager.remove_device(&phone).expect("remove");
    assert_eq!(manager.completed_activation().expect("completed"), None);
    assert!(!manager.has_enrollments().expect("enrollments"));
    let restarted = PairingManager::default();
    restarted
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert_eq!(
        restarted
            .revoked_device_ids("vault-1")
            .expect("revoked")
            .len(),
        1
    );
}

fn desktop_manager(root: &Path) -> PairingManager {
    let manager = PairingManager::default();
    manager
        .initialize(root.to_path_buf())
        .expect("initialize desktop");
    manager
}

fn desktop_with_phone(root: &Path) -> PairingManager {
    let manager = desktop_manager(root);
    enroll_device(&manager, "Phone", 100);
    manager
}

fn outgoing_archive(manager: &PairingManager, transfer_id: &str) -> PathBuf {
    manager
        .outgoing_snapshot_paths(transfer_id)
        .expect("outgoing paths")
        .1
}

/// Writes an archive into staging for `transfer_id` and returns the metadata that describes it,
/// as the coordinator does before it offers a copy to the phone.
fn stage_outgoing_copy(manager: &PairingManager, transfer_id: &str) -> BundleMetadata {
    let archive = outgoing_archive(manager, transfer_id);
    fs::write(&archive, format!("archive {transfer_id}")).expect("write archive");
    let phone = manager
        .enrolled_peers()
        .expect("enrolled peers")
        .into_iter()
        .find(|peer| peer.device_label == "Phone")
        .expect("enrolled phone");
    BundleMetadata {
        protocol_version: PROTOCOL_VERSION,
        compatibility: crate::protocol::test_compatibility(),
        vault_id: "vault-1".to_string(),
        device_id: phone.device_id,
        transfer_id: transfer_id.to_string(),
        archive_bytes: archive.metadata().expect("archive size").len(),
        archive_sha256: crate::protocol::sha256_file(&archive).expect("archive digest"),
        derived_state_stale: false,
    }
}

#[test]
fn an_outgoing_copy_is_released_when_its_lifetime_passes_or_the_clock_moves_back() {
    for (label, offset_ms) in [
        ("lifetime-passed", OUTGOING_TRANSFER_LIFETIME_MS),
        ("clock-moved-back", -1),
    ] {
        let temporary = TestDirectory::new(label);
        let manager = desktop_with_phone(temporary.path());
        let metadata = stage_outgoing_copy(&manager, "transfer-expiring");
        let prepared_at_ms = crate::protocol::unix_time_ms();
        manager
            .begin_outgoing_transfer(metadata, prepared_at_ms)
            .expect("offer outgoing copy");
        assert!(
            manager
                .active_outgoing_transfer(prepared_at_ms + OUTGOING_TRANSFER_LIFETIME_MS - 1)
                .expect("still offered")
                .is_some()
        );

        assert_eq!(
            manager
                .active_outgoing_transfer(prepared_at_ms + offset_ms)
                .expect("released"),
            None
        );
        assert!(manager.outgoing_bundle("transfer-expiring").is_err());
        assert!(!outgoing_archive(&manager, "transfer-expiring").exists());
        let restarted = desktop_manager(temporary.path());
        assert!(!restarted.has_pending_transfer().expect("pending"));
    }
}

#[test]
fn an_expired_outgoing_copy_does_not_hold_the_coordinator_busy() {
    let temporary = TestDirectory::new("expired-busy");
    let manager = desktop_with_phone(temporary.path());
    let laptop = enroll_device(&manager, "Laptop", 200);
    let stale = stage_outgoing_copy(&manager, "transfer-stale");
    let long_ago_ms = crate::protocol::unix_time_ms() - OUTGOING_TRANSFER_LIFETIME_MS - 1;
    manager
        .begin_outgoing_transfer(stale, long_ago_ms)
        .expect("offer stale copy");

    assert!(!manager.has_pending_transfer().expect("pending"));
    assert!(!outgoing_archive(&manager, "transfer-stale").exists());
    manager
        .remove_device(&laptop)
        .expect("remove after the copy expired");
    let fresh = stage_outgoing_copy(&manager, "transfer-fresh");
    manager
        .begin_outgoing_transfer(fresh, crate::protocol::unix_time_ms())
        .expect("offer a new copy");
}

/// A test label and a change made to the state folder and the archive while the app is stopped.
type RestartDamage = (&'static str, fn(&Path, &Path));

#[test]
fn a_restart_serves_the_stored_copy_only_while_it_is_usable() {
    let cases: [RestartDamage; 3] = [
        ("archive-missing", |_, archive| {
            fs::remove_file(archive).expect("remove archive");
        }),
        ("archive-changed", |_, archive| {
            fs::write(archive, b"tampered").expect("change archive");
        }),
        ("expired-while-stopped", |root, _| {
            let path = root.join(PAIRING_STATE_FILE);
            let mut value: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).expect("read state")).expect("decode");
            value["outgoingTransfer"]["expiresAtMs"] = serde_json::json!(1);
            fs::write(&path, serde_json::to_vec(&value).expect("encode")).expect("write");
        }),
    ];
    for (label, damage) in cases {
        let temporary = TestDirectory::new(label);
        let manager = desktop_with_phone(temporary.path());
        let metadata = stage_outgoing_copy(&manager, "transfer-restart");
        manager
            .begin_outgoing_transfer(metadata, crate::protocol::unix_time_ms())
            .expect("offer outgoing copy");
        let archive = outgoing_archive(&manager, "transfer-restart");
        drop(manager);
        damage(temporary.path(), &archive);

        let restarted = desktop_manager(temporary.path());
        assert!(
            !restarted.has_pending_transfer().expect("pending"),
            "{label}"
        );
        assert!(restarted.outgoing_bundle("transfer-restart").is_err());
        assert!(!archive.exists(), "{label}");
        assert!(!state_text(temporary.path()).contains("transfer-restart"));
    }
}

#[test]
fn an_outgoing_copy_is_offered_only_to_a_device_enrolled_for_its_vault_and_only_one_at_a_time() {
    let temporary = TestDirectory::new("offer-rules");
    let manager = desktop_with_phone(temporary.path());
    let now_ms = crate::protocol::unix_time_ms();

    let mut unknown = stage_outgoing_copy(&manager, "transfer-unknown");
    unknown.device_id = "device-unknown".to_string();
    assert!(manager.begin_outgoing_transfer(unknown, now_ms).is_err());
    assert!(!outgoing_archive(&manager, "transfer-unknown").exists());

    let mut other_vault = stage_outgoing_copy(&manager, "transfer-other-vault");
    other_vault.vault_id = "vault-2".to_string();
    assert!(
        manager
            .begin_outgoing_transfer(other_vault, now_ms)
            .is_err()
    );
    assert!(!outgoing_archive(&manager, "transfer-other-vault").exists());

    let first = stage_outgoing_copy(&manager, "transfer-first");
    manager
        .begin_outgoing_transfer(first, now_ms)
        .expect("offer first copy");
    let second = stage_outgoing_copy(&manager, "transfer-second");
    let busy = manager
        .begin_outgoing_transfer(second, now_ms)
        .expect_err("refuse a second copy");
    assert!(busy.contains("already serving"), "{busy}");
    assert!(!outgoing_archive(&manager, "transfer-second").exists());
    assert!(outgoing_archive(&manager, "transfer-first").exists());
    assert!(manager.outgoing_bundle("transfer-first").is_ok());
}

#[test]
fn a_stored_copy_without_an_expiry_is_refused() {
    let temporary = TestDirectory::new("no-expiry");
    let manager = desktop_with_phone(temporary.path());
    let metadata = stage_outgoing_copy(&manager, "transfer-no-expiry");
    manager
        .begin_outgoing_transfer(metadata, crate::protocol::unix_time_ms())
        .expect("offer outgoing copy");
    drop(manager);
    assert_stored_state_refused(
        temporary.path(),
        |state| {
            state["outgoingTransfer"]
                .as_object_mut()
                .expect("outgoing transfer")
                .remove("expiresAtMs");
        },
        "expiresAtMs",
    );
}

#[test]
fn the_first_start_derives_the_device_id_from_the_certificate_and_keeps_it() {
    let temporary = TestDirectory::new("derived-id");
    let ensured = ensure_device_identity(temporary.path()).expect("mint before any manager");
    let manager = PairingManager::default();
    let device_id = manager
        .initialize(temporary.path().to_path_buf())
        .expect("initialize");
    assert_eq!(device_id, ensured);
    assert_eq!(manager.device_id().expect("device id"), device_id);
    let certificate = manager.certificate().expect("certificate");
    assert_eq!(
        device_id,
        device_id_of(certificate.as_ref()).expect("derived device id")
    );
    let restarted = PairingManager::default()
        .initialize(temporary.path().to_path_buf())
        .expect("restart");
    assert_eq!(restarted, device_id);
}

#[test]
fn a_stored_id_that_does_not_match_its_certificate_is_refused() {
    for device_id in ["device-desktop", "d-tcqtgpbwk9t3dcprf29ykxf6a3jmjv3a"] {
        let temporary = TestDirectory::new("mismatched-id");
        ensure_device_identity(temporary.path()).expect("mint");
        assert_stored_state_refused(
            temporary.path(),
            |state| state["identity"]["deviceId"] = device_id.into(),
            "pairing identity does not match its certificate",
        );
        assert!(ensure_device_identity(temporary.path()).is_err());
    }
}
