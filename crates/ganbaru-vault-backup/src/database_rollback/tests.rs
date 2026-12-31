use super::*;
use chrono::{DateTime, TimeZone, Utc};
use ganbaru_vault::rollbacks::{move_database_to_rollback, retain_other_vault, rollback_root};
use ganbaru_vault::{VAULT_MANIFEST_FILE, test_support::unique_path};
use sqlx::Row;
use std::fs;
use std::path::PathBuf;

fn test_vault(name: &str) -> PathBuf {
    let path = unique_path(name);
    fs::create_dir_all(&path).unwrap();
    path
}

fn at(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 18, 7, 0, second).unwrap()
}

const BEFORE_RESET: &str = "PRAGMA application_id = 1";
const AFTER_RESET: &str = "PRAGMA application_id = 2";

async fn create_database(vault: &Path, marker_pragma: &'static str) {
    ganbaru_db::test_support::write_migrated_database(database_file(vault, ""))
        .await
        .unwrap();
    let registry = ganbaru_db::DatabasePoolRegistry::default();
    let pool = registry
        .connect_path(database_file(vault, ""))
        .await
        .unwrap();
    sqlx::query(marker_pragma).execute(&pool).await.unwrap();
    registry.close_all().await.unwrap();
}

async fn marker(vault: &Path) -> i64 {
    let registry = ganbaru_db::DatabasePoolRegistry::default();
    let pool = registry
        .connect_path_read_only(database_file(vault, ""))
        .await
        .unwrap();
    let row = sqlx::query("PRAGMA application_id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let value: i64 = row.try_get(0).unwrap();
    registry.close_all().await.unwrap();
    value
}

fn write_manifest(vault: &Path, vault_id: &str) {
    let manifest = format!(
        r#"{{"app":"ganbaru","schemaVersion":1,"vaultId":"{vault_id}","displayName":"Vault","createdAt":"2026-10-20T00:00:00Z","hasData":true}}"#
    );
    fs::write(vault.join(VAULT_MANIFEST_FILE), manifest).unwrap();
}

#[tokio::test]
async fn another_vault_rollback_is_refused_while_enrolled_on_android() {
    use crate::encrypted_backup::{ENROLLED_ANDROID_RESTORE_ERROR, RestorePlatform};
    use ganbaru_peers::sync::lan::receiver::test_enrolled_phone;
    let vault = test_vault("other-vault-enrolled");
    write_manifest(&vault, "vault-a");
    create_database(&vault, BEFORE_RESET).await;
    let kept_a = retain_other_vault(&vault, at(2)).unwrap();
    write_manifest(&vault, "vault-b");
    create_database(&vault, AFTER_RESET).await;
    let pairing_root = test_vault("other-vault-pairing");
    let phone = test_enrolled_phone(&pairing_root);

    let (_, other) = validate_rollback(&vault, &kept_a).await.unwrap();
    assert!(other.is_other_vault());
    let enrolled = phone.is_enrolled().unwrap();
    assert_eq!(
        refuse_other_vault_rollback(RestorePlatform::Android, &other, enrolled),
        Err(ENROLLED_ANDROID_RESTORE_ERROR.to_string())
    );
    assert_eq!(
        refuse_other_vault_rollback(RestorePlatform::Desktop, &other, enrolled),
        Ok(())
    );
    let same = Retention::default().claimed_by("vault-b");
    assert_eq!(
        refuse_other_vault_rollback(RestorePlatform::Android, &same, enrolled),
        Ok(()),
        "a copy of the same vault is not another vault"
    );
    phone.leave().unwrap();
    assert_eq!(
        refuse_other_vault_rollback(
            RestorePlatform::Android,
            &other,
            phone.is_enrolled().unwrap()
        ),
        Ok(()),
        "a phone that left sync restores another vault's copy"
    );
    let _ = fs::remove_dir_all(vault);
    let _ = fs::remove_dir_all(pairing_root);
}

fn enrolled(device_id: &str, removed_revision: Option<u64>) -> ganbaru_sync::EnrolledDevice {
    ganbaru_sync::EnrolledDevice {
        device_id: device_id.to_string(),
        device_key: ganbaru_sync_contracts::DevicePublicKey::from_bytes([7; 32]),
        tls_fingerprint: [0; 32],
        label: None,
        kind: ganbaru_sync_contracts::DeviceKind::Desktop,
        role: ganbaru_sync_contracts::DeviceRole::Member,
        enrolled_revision: 1,
        removed_revision,
        may_return: false,
        held: false,
        encryption_key: None,
    }
}

fn authorization_view(
    anchor: &str,
    devices: Vec<ganbaru_sync::EnrolledDevice>,
) -> AuthorizationView {
    let admin = ganbaru_sync_contracts::AdminPublicKey::from_bytes([3; 32]);
    AuthorizationView {
        epoch: 1,
        revision: 4,
        entry_hash: [1; 32],
        anchor_device_id: anchor.to_string(),
        frozen_at: None,
        catch_up: None,
        charter: [2; 32],
        recovery_admin_key: admin,
        kit_admin_key: admin,
        retired_admin_keys: std::collections::BTreeSet::new(),
        offered_admin_keys: std::collections::BTreeSet::new(),
        devices,
        discovery_key: [4; 32],
        previous_discovery_key: None,
        key_epoch: 0,
        recovery_encryption_key: None,
        pending_removal: None,
        server: None,
        closed_revision: None,
        owner: ganbaru_contacts::PersonPublicKey::from_bytes([3; 32]),
    }
}

#[test]
fn log_head_counts_only_live_other_devices() {
    let view = authorization_view(
        "device-a",
        vec![
            enrolled("device-a", None),
            enrolled("device-b", None),
            enrolled("device-c", Some(3)),
        ],
    );
    let head = log_head_of(&view, "device-a");
    assert_eq!(
        head,
        LogHead {
            entry_hash: [1; 32],
            anchored_here: true,
            other_live_devices: 1,
        },
        "a removed device does not count as live"
    );
    let member = log_head_of(&view, "device-b");
    assert!(!member.anchored_here);
    assert_eq!(member.other_live_devices, 1);
}

fn head(entry_hash: u8, anchored_here: bool, other_live_devices: usize) -> LogHead {
    LogHead {
        entry_hash: [entry_hash; 32],
        anchored_here,
        other_live_devices,
    }
}

#[test]
fn rewinds_live_anchor_refuses_only_a_different_head_with_live_devices() {
    let live = head(1, true, 2);
    assert!(
        rewinds_live_anchor(Some(&live), Some(&head(9, true, 2))),
        "a copy behind a live anchor's head rewinds it"
    );
    assert!(
        rewinds_live_anchor(Some(&live), None),
        "a copy with no log does not show it holds the anchor's head"
    );
    assert!(
        !rewinds_live_anchor(Some(&live), Some(&head(1, true, 2))),
        "an equal head rewinds nothing"
    );
    assert!(
        !rewinds_live_anchor(Some(&head(1, true, 0)), Some(&head(9, true, 0))),
        "a sole device has nobody following its head"
    );
    assert!(
        !rewinds_live_anchor(Some(&head(1, false, 2)), Some(&head(9, false, 2))),
        "a member is repaired by its outbox and the restored writer rules"
    );
    assert!(
        !rewinds_live_anchor(None, Some(&head(9, true, 2))),
        "a live vault with no readable log has no head to protect"
    );
    assert!(!rewinds_live_anchor(None, None));
}

#[tokio::test]
async fn rewinds_live_anchor_lets_an_unreadable_live_database_roll_back() {
    let vault = test_vault("anchor-rewind-unreadable");
    write_manifest(&vault, "vault-a");
    create_database(&vault, BEFORE_RESET).await;
    let copy = move_database_to_rollback(&vault, at(1)).unwrap().unwrap();
    let copy_dir = rollback_root(&vault).join(&copy);
    assert_eq!(
        readable_log_head(&database_file(&copy_dir, ""), "vault-a", "device-a").await,
        None,
        "a database with no log has no head"
    );
    fs::write(database_file(&vault, ""), b"not a database").unwrap();

    assert_eq!(
        readable_log_head(&database_file(&vault, ""), "vault-a", "device-a").await,
        None
    );
    assert_eq!(
        refuse_anchor_rewind(&vault, &copy_dir, "device-a").await,
        Ok(())
    );
    restore_rollback(&vault, &copy, at(2)).await.unwrap();
    assert_eq!(marker(&vault).await, 1);
    let _ = fs::remove_dir_all(vault);
}
