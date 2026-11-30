//! The device-local quarantine file.

use super::TestDirectory;
use crate::quarantine::{MAX_QUARANTINE_BYTES, MAX_QUARANTINED_DEVICES, Quarantine};
use ganbaru_sync_contracts::device_id_for_fingerprint;

const DEVICE_B: &str = "d-dc2rqasmm13xr7ckxkrjf6ra01tvtcxp";
const DEVICE_C: &str = "d-fc7z60vqzm5v93x6xwc4t6kf3qxhng6m";

#[test]
fn quarantine_persists_devices_until_lifted_and_refuses_malformed_files() {
    let directory = TestDirectory::new("quarantine");
    let path = directory.vault_files().quarantine_path();
    let mut quarantine = Quarantine::load(&path).expect("missing file is empty");
    assert!(quarantine.devices().is_empty());

    assert!(quarantine.add(DEVICE_B).expect("quarantine"));
    assert!(!quarantine.add(DEVICE_B).expect("quarantine again"));
    assert!(quarantine.add(DEVICE_C).expect("quarantine another"));
    let reloaded = Quarantine::load(&path).expect("reload");
    assert!(reloaded.contains(DEVICE_B) && reloaded.contains(DEVICE_C));

    assert!(quarantine.lift(DEVICE_B).expect("lift"));
    assert!(!quarantine.lift(DEVICE_B).expect("lift again"));
    let reloaded = Quarantine::load(&path).expect("reload after lift");
    assert!(!reloaded.contains(DEVICE_B) && reloaded.contains(DEVICE_C));

    std::fs::write(&path, vec![b' '; MAX_QUARANTINE_BYTES + 1]).expect("write oversized");
    assert!(Quarantine::load(&path).is_err());
}

#[test]
fn quarantine_takes_only_ids_a_certificate_can_derive() {
    let directory = TestDirectory::new("quarantine-ids");
    let path = directory.vault_files().quarantine_path();
    let mut quarantine = Quarantine::load(&path).expect("missing file is empty");
    assert!(quarantine.add(DEVICE_B).expect("quarantine"));

    let too_long = format!("{DEVICE_B}0");
    let upper = DEVICE_B.to_uppercase();
    for device_id in ["", "device-b", "d-", &too_long, &upper] {
        assert!(quarantine.add(device_id).is_err(), "{device_id}");
    }
    assert_eq!(quarantine.devices().len(), 1);
    for device_id in ["", "device-b", "d-", &too_long, &upper] {
        std::fs::write(
            &path,
            format!(r#"{{"schemaVersion":2,"devices":["{device_id}"]}}"#),
        )
        .expect("write malformed");
        let error = Quarantine::load(&path).expect_err("a malformed id");
        assert!(error.contains("malformed"), "{device_id}: {error}");
    }
}

#[test]
fn a_quarantine_of_another_schema_version_is_refused_by_name() {
    let directory = TestDirectory::new("quarantine-schema");
    let path = directory.vault_files().quarantine_path();
    let mut quarantine = Quarantine::load(&path).expect("missing file is empty");
    assert!(quarantine.add(DEVICE_B).expect("quarantine"));
    for version in [1, 3] {
        let bytes = format!(r#"{{"schemaVersion":{version},"devices":["{DEVICE_B}"]}}"#);
        std::fs::write(&path, &bytes).expect("write another version");
        let error = Quarantine::load(&path).expect_err("another version");
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(error.contains("schema version"), "{error}");
        assert_eq!(std::fs::read(&path).expect("kept file"), bytes.as_bytes());
    }
}

#[test]
fn a_full_quarantine_fits_its_file_and_refuses_another_device() {
    let directory = TestDirectory::new("quarantine-full");
    let path = directory.vault_files().quarantine_path();
    let mut quarantine = Quarantine::load(&path).expect("missing file is empty");
    let id = |index: usize| {
        let mut fingerprint = [0; 32];
        fingerprint[..8].copy_from_slice(&index.to_be_bytes());
        device_id_for_fingerprint(&fingerprint).expect("device id")
    };
    for index in 0..MAX_QUARANTINED_DEVICES {
        assert!(quarantine.add(&id(index)).expect("quarantine"));
    }
    assert!(quarantine.add(&id(MAX_QUARANTINED_DEVICES)).is_err());
    let reloaded = Quarantine::load(&path).expect("reload a full quarantine");
    assert_eq!(reloaded.devices().len(), MAX_QUARANTINED_DEVICES);
}
