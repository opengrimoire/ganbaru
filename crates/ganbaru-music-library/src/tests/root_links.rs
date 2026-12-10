use sqlx::SqlitePool;

use super::pool;
use crate::root_links::{RootDeviceLink, linked_root_devices, reconcile_root_links};

const THIS_DEVICE: &str = "device-this";
const OTHER_DEVICE: &str = "device-other";
const NOW_MS: i64 = 1_800_000_000_000;

async fn seed_root(pool: &SqlitePool, id: &str) {
    sqlx::query(
        "INSERT INTO music_local_roots (id, name, created_at_ms, updated_at_ms)
         VALUES (?, ?, ?, ?)",
    )
    .bind(id)
    .bind(id)
    .bind(NOW_MS)
    .bind(NOW_MS)
    .execute(pool)
    .await
    .unwrap();
}

/// Every row as `device:root:linked`, ordered by device and root.
async fn rows(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT device_id || ':' || root_id || ':' || linked FROM music_root_device_links
         ORDER BY device_id, root_id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn bound(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

fn link(root_id: &str, device_id: &str) -> RootDeviceLink {
    RootDeviceLink {
        root_id: root_id.to_string(),
        device_id: device_id.to_string(),
    }
}

#[test]
fn binding_links_each_existing_root_and_ignores_missing_ones() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        seed_root(&pool, "root-a").await;
        seed_root(&pool, "root-b").await;
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a", "root-gone"]), NOW_MS)
            .await
            .unwrap();
        assert_eq!(rows(&pool).await, ["device-this:root-a:1"]);
        assert_eq!(
            linked_root_devices(&pool).await.unwrap(),
            [link("root-a", THIS_DEVICE)]
        );
    });
}

#[test]
fn unbinding_keeps_the_row_unlinked_and_binding_again_links_it() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        seed_root(&pool, "root-a").await;
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a"]), NOW_MS)
            .await
            .unwrap();
        reconcile_root_links(&pool, THIS_DEVICE, &[], NOW_MS + 1)
            .await
            .unwrap();
        assert_eq!(rows(&pool).await, ["device-this:root-a:0"]);
        assert!(linked_root_devices(&pool).await.unwrap().is_empty());

        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a"]), NOW_MS + 2)
            .await
            .unwrap();
        assert_eq!(rows(&pool).await, ["device-this:root-a:1"]);
        let updated: i64 = sqlx::query_scalar("SELECT updated_at_ms FROM music_root_device_links")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(updated, NOW_MS + 2);
    });
}

#[test]
fn reconciling_unchanged_bindings_writes_nothing() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        seed_root(&pool, "root-a").await;
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a"]), NOW_MS)
            .await
            .unwrap();
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a"]), NOW_MS + 5)
            .await
            .unwrap();
        let updated: i64 = sqlx::query_scalar("SELECT updated_at_ms FROM music_root_device_links")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(updated, NOW_MS);
    });
}

#[test]
fn reconciling_one_device_leaves_other_devices_links() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        seed_root(&pool, "root-a").await;
        seed_root(&pool, "root-b").await;
        reconcile_root_links(&pool, OTHER_DEVICE, &bound(&["root-a"]), NOW_MS)
            .await
            .unwrap();
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-b"]), NOW_MS)
            .await
            .unwrap();
        reconcile_root_links(&pool, THIS_DEVICE, &[], NOW_MS + 1)
            .await
            .unwrap();
        assert_eq!(
            rows(&pool).await,
            ["device-other:root-a:1", "device-this:root-b:0"]
        );
    });
}

#[test]
fn removing_a_root_removes_its_links() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        seed_root(&pool, "root-a").await;
        seed_root(&pool, "root-b").await;
        reconcile_root_links(&pool, THIS_DEVICE, &bound(&["root-a", "root-b"]), NOW_MS)
            .await
            .unwrap();
        reconcile_root_links(&pool, OTHER_DEVICE, &bound(&["root-a"]), NOW_MS)
            .await
            .unwrap();
        sqlx::query("DELETE FROM music_local_roots WHERE id = 'root-a'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(rows(&pool).await, ["device-this:root-b:1"]);
        assert_eq!(
            linked_root_devices(&pool).await.unwrap(),
            [link("root-b", THIS_DEVICE)]
        );
    });
}

#[test]
fn reconciling_refuses_a_blank_device() {
    crate::test_support::block_on(async {
        let pool = pool().await;
        assert!(reconcile_root_links(&pool, " ", &[], NOW_MS).await.is_err());
    });
}
