//! Paired vault of the idle ledger: a phone enrolled with a served coordinator, whose service
//! passes run one at a time while the hub counts the requests it answers.

use super::forks::{EnrolledPhone, enrolled_phone_counting, open_host};
use super::{PASS_WAIT, SyncRuntime};
use crate::sync::host::HeadlessHost;
use ganbaru_sync_replica::service::test_support::{PassEnd, ServicePasses};
use sqlx::SqlitePool;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How one service pass ended.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LedgerPass {
    /// What the service loop waits for next.
    pub(crate) end: PassEnd,
    /// Whether the status changed, which the app host emits to its windows.
    pub(crate) status_changed: bool,
}

/// The passes of one service run of `host`, with the status of each compared to the last.
pub(crate) struct LedgerService {
    host: HeadlessHost,
    runtime: SyncRuntime,
    passes: ServicePasses,
}

impl LedgerService {
    /// A service run of the vault active in `config_dir` that has not run a pass.
    pub(crate) fn open(config_dir: &std::path::Path) -> Self {
        let runtime = SyncRuntime::default();
        Self {
            host: open_host(config_dir),
            passes: ServicePasses::new(&runtime),
            runtime,
        }
    }

    /// Tells the service whether the app is in the foreground.
    pub(crate) fn set_foreground(&self, visible: bool) {
        self.runtime.set_foreground(visible);
    }

    /// Runs the next pass.
    pub(crate) async fn pass(&mut self) -> LedgerPass {
        let before = self.runtime.status().expect("status before the pass");
        let end = tokio::time::timeout(PASS_WAIT, self.passes.pass(&self.host, &self.runtime))
            .await
            .expect("the pass finishes");
        let after = self.runtime.status().expect("status after the pass");
        LedgerPass {
            end,
            status_changed: before != after,
        }
    }

    /// Whether a commit after the last pass leaves the service loop waiting.
    pub(crate) async fn commit_quiet(&self) -> bool {
        self.passes.commit_quiet(&self.host).await
    }
}

/// A phone enrolled with a coordinator that serves it over the loopback listener.
pub(crate) struct PairedVault {
    phone: EnrolledPhone,
    requests: Arc<AtomicUsize>,
}

impl PairedVault {
    /// Pairs and enrolls the phone and runs the passes that push its first writer.
    pub(crate) async fn open(label: &str) -> Self {
        let requests = Arc::new(AtomicUsize::new(0));
        let phone = enrolled_phone_counting(label, Arc::clone(&requests)).await;
        Self { phone, requests }
    }

    /// The vault connection the phone's passes and its other background owners share.
    pub(crate) async fn pool(&self) -> SqlitePool {
        crate::runtime::vault_pools()
            .connect_path(&self.phone.phone_database)
            .await
            .expect("open phone vault")
    }

    /// The id the phone's pairing identity derives.
    pub(crate) fn device_id(&self) -> String {
        super::installation_device(&self.phone.config_dir)
    }

    /// A service run of the phone.
    pub(crate) fn service(&self) -> LedgerService {
        LedgerService::open(&self.phone.config_dir)
    }

    /// How many requests the hub answered so far. Each one is a network round trip.
    pub(crate) fn round_trips(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// Closes the vaults of both devices.
    pub(crate) async fn close(self) {
        crate::runtime::vault_pools()
            .close_path(&self.phone.phone_database)
            .await
            .expect("close phone vault");
        self.phone.close().await;
    }
}
