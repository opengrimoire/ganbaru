//! The sync service run by a [`Host`], without a user interface runtime.

#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

mod platform;
mod support;

use ganbaru_host::Host;
use ganbaru_notes::{NotePageCreate, NoteParent, guarded};
use ganbaru_vault::quiescence::RunningTerminals;
use sqlx::SqlitePool;
use std::time::Duration;
use support::{DATABASE_URL, TemporaryDevice};
use tokio::runtime::Handle;

const WAIT_LIMIT: Duration = Duration::from_secs(20);
const FIRST_PAGE: &str = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c21";
const SECOND_PAGE: &str = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c31";

async fn open_vault(host: &Host) -> SqlitePool {
    host.person()
        .connect(DATABASE_URL)
        .await
        .expect("open the vault")
}

async fn create_page(pool: &SqlitePool, id: &str) {
    guarded::create_page(
        pool,
        NotePageCreate {
            id: id.to_string(),
            title: "Synced page".to_string(),
            parent: NoteParent::Workspace { workspace: true },
            folder_id: None,
            project_id: None,
            first_block_id: format!("{}f", &id[..id.len() - 1]),
            after_block_id: None,
            properties: None,
        },
    )
    .await
    .expect("create the page");
}

async fn sealed_operations(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM sync_ops")
        .fetch_one(pool)
        .await
        .expect("count the sealed operations")
}

/// Waits until the service sealed every change and returns how many operations the vault holds.
async fn wait_until_sealed(host: &Host, pool: &SqlitePool, more_than: i64) -> i64 {
    let sealed = tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            let waiting: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_capture")
                .fetch_one(pool)
                .await
                .expect("count the captured changes");
            let sealed = sealed_operations(pool).await;
            if waiting == 0 && sealed > more_than {
                return sealed;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    sealed.unwrap_or_else(|_| {
        panic!(
            "the service did not seal the changes: {:?}",
            ganbaru_peers::sync::controls::sync_status(host.sync())
        )
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_service_seals_changes_through_a_vault_transition_and_a_stop_leaves_no_task() {
    let idle_tasks = Handle::current().metrics().num_alive_tasks();
    let device = TemporaryDevice::new();
    let host = Host::new(platform::platform(&device));
    let vault_id = host.vault().vault_id().expect("the active vault");
    host.vault()
        .sync_files(&vault_id)
        .and_then(|files| files.mark_server_sync())
        .expect("turn sync on for the vault");
    let pool = open_vault(&host).await;
    host.start();

    create_page(&pool, FIRST_PAGE).await;
    let first = wait_until_sealed(&host, &pool, 0).await;
    let transition = host
        .begin_vault_transition(RunningTerminals::Block)
        .await
        .expect("pause the services");
    drop(pool);
    transition.finish().expect("resume the services");

    let pool = open_vault(&host).await;
    create_page(&pool, SECOND_PAGE).await;
    let second = wait_until_sealed(&host, &pool, first).await;
    assert!(second > first);
    drop(pool);

    assert!(
        host.stop(Duration::from_secs(5))
            .await
            .expect("stop the host"),
        "every task ended"
    );
    let left = tokio::time::timeout(Duration::from_secs(5), async {
        while Handle::current().metrics().num_alive_tasks() > idle_tasks {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        left.is_ok(),
        "{} tasks outlive the host",
        Handle::current().metrics().num_alive_tasks()
    );
}
