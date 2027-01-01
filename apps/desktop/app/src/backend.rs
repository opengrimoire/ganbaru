//! The services of this process, from the admitted vault to the last task.

use crate::admission::{AdmittedVault, Refusal, admit};
use crate::platform::{AppFolders, KeyStores, Receivers, host_platform};
use crate::services::{Bridge, LastWrites};
use ganbaru_host::Host;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;

/// How long the exit waits for the database pools to close.
const CLOSE_POOLS_LIMIT: Duration = Duration::from_secs(3);

/// How long the exit then waits for blocking work that cannot be canceled.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(2);

/// The running services. A process has one at a time.
pub struct Backend {
    runtime: Runtime,
    bridge: Bridge,
    host: Arc<Host>,
    vault: AdmittedVault,
}

impl Backend {
    /// Opens the vault at `vault` and starts every service except the timers, which wait for the
    /// first content.
    ///
    /// # Errors
    ///
    /// Fails when the vault must not be opened. Nothing runs then.
    pub fn start(
        folders: &AppFolders,
        vault: &Path,
        keys: KeyStores,
        receivers: Receivers,
    ) -> Result<Self, Refusal> {
        let runtime = service_runtime()
            .map_err(|error| Refusal::Failed(format!("start the service runtime: {error}")))?;
        let vault = runtime.block_on(admit(&folders.config, vault))?;
        let host = {
            let _entered = runtime.enter();
            let host = Host::new(host_platform(
                folders,
                runtime.handle().clone(),
                keys,
                receivers,
            ));
            if let Err(error) = host.recover() {
                return Err(release_after(vault, &host, error));
            }
            if let Err(error) = host.clear_distraction_enforcement() {
                eprintln!("old distraction enforcement state is not cleared: {error}");
            }
            host.start();
            host
        };
        #[cfg(target_os = "linux")]
        runtime.spawn(ganbaru_chat_providers::process::probe_resource_scope());
        Ok(Self {
            bridge: Bridge::new(runtime.handle().clone()),
            runtime,
            host: Arc::new(host),
            vault,
        })
    }

    /// The composed services.
    pub fn host(&self) -> &Arc<Host> {
        &self.host
    }

    /// The way from the interface to the services.
    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }

    /// Waits for the writes of the interface, saves what is due, ends every task, and frees the
    /// vault.
    pub fn finish(self) {
        let Self {
            runtime,
            bridge,
            host,
            vault,
        } = self;
        runtime.block_on(async {
            match bridge.finish_writes().await {
                LastWrites::Saved => {}
                writes => eprintln!("the last writes before the services stopped: {writes:?}"),
            }
            host.finish_before_exit(|| {}).await;
            match tokio::time::timeout(CLOSE_POOLS_LIMIT, host.vault().close_pools()).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => eprintln!("the vault was not closed cleanly: {error}"),
                Err(_) => eprintln!("the vault was still in use at the exit"),
            }
        });
        runtime.shutdown_timeout(SHUTDOWN_LIMIT);
        host.release();
        drop(vault);
    }
}

#[cfg(not(test))]
fn service_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("ganbaru-services")
        .build()
}

#[cfg(test)]
use crate::test_support::service_runtime;

fn release_after(vault: AdmittedVault, host: &Host, error: String) -> Refusal {
    host.release();
    drop(vault);
    Refusal::Failed(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDevice;
    use ganbaru_notes::{NotePageCreate, NoteParent, guarded, reads};
    use ganbaru_vault::vault_lock::{VaultLockStatus, process_vault_lock};

    const PAGE_ID: &str = "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c01";

    fn page() -> NotePageCreate {
        NotePageCreate {
            id: PAGE_ID.to_owned(),
            title: "Kept page".to_owned(),
            parent: NoteParent::Workspace { workspace: true },
            folder_id: None,
            project_id: None,
            first_block_id: "0f6e1c1a-5b0e-4a53-9f0c-2d1f6a7b8c02".to_owned(),
            after_block_id: None,
            properties: None,
        }
    }

    #[test]
    fn a_second_start_reads_what_the_first_run_wrote() {
        let device = TestDevice::new();
        let first = device.start().expect("the first start");
        assert!(first.host().focus().is_some());
        assert!(first.host().music().is_none());
        first.host().start_timers();
        first.runtime.block_on(async {
            let pool = first
                .host()
                .vault()
                .connect()
                .await
                .expect("open the vault");
            guarded::create_page(&pool, page())
                .await
                .expect("create a page");
        });
        let tasks = first.runtime.handle().clone();
        assert!(tasks.metrics().num_alive_tasks() > 0);
        first.finish();
        assert_eq!(tasks.metrics().num_alive_tasks(), 0);
        assert_eq!(process_vault_lock().status(), VaultLockStatus::NotHeld);

        let second = device.start().expect("the second start");
        second.runtime.block_on(async {
            let pool = second
                .host()
                .vault()
                .connect()
                .await
                .expect("open the vault");
            reads::load_page(&pool, PAGE_ID)
                .await
                .expect("the page is still there");
        });
        second.finish();
    }

    #[test]
    fn a_refused_start_leaves_the_vault_free() {
        let device = TestDevice::with_vault_id("vault-of-a-person");
        assert!(matches!(
            device.start(),
            Err(Refusal::NotAMeasurementVault { .. })
        ));
        assert_eq!(process_vault_lock().status(), VaultLockStatus::NotHeld);
    }
}
