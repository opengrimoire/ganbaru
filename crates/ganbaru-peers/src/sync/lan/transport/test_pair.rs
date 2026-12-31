//! A phone and a coordinator desktop over the loopback listener, for tests of this and dependent crates.

use super::*;
use crate::sync::lan::enrollment_approval::{
    EnrollmentApprovals, EnrollmentDecision, PendingEnrollmentView,
};
use crate::sync::lan::protocol::DeviceKind;
use ganbaru_vault::test_support::TestDirectory;
use tokio::net::TcpListener;

pub(crate) struct LocalPair {
    pub(super) _desktop_root: TestDirectory,
    pub(super) _phone_root: TestDirectory,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) desktop: PairingManager,
    pub(super) phone: PairingManager,
    pub(super) invitation: PairingInvitation,
    pub(super) approvals: EnrollmentApprovals,
    pub(super) shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl LocalPair {
    /// A coordinator serving `hub` that presents `charter` at pairing, as the coordinator of a
    /// vault whose space it founded does. Its pairing identity lives in `desktop_root`.
    pub(crate) async fn start_with_hub_charter(
        desktop_root: TestDirectory,
        hub: Option<crate::sync::hub::SyncHub>,
        charter: PinnedCharter,
    ) -> Self {
        Self::start_on(
            desktop_root,
            server::limits::ConnectionLimits::default(),
            CoordinatorServices {
                hub,
                enrollment_sealer: Some(std::sync::Arc::new(move || {
                    let charter = charter.clone();
                    Box::pin(async move { Ok(Some(charter)) })
                })),
                ..CoordinatorServices::default()
            },
        )
        .await
    }

    pub(crate) async fn start_on(
        desktop_root: TestDirectory,
        limits: server::limits::ConnectionLimits,
        services: CoordinatorServices,
    ) -> Self {
        let approvals = services.approvals.clone();
        let phone_root = TestDirectory::new("phone");
        let desktop = PairingManager::default();
        desktop
            .initialize(desktop_root.path().to_path_buf())
            .expect("initialize desktop");
        let phone = PairingManager::default();
        phone
            .initialize(phone_root.path().to_path_buf())
            .expect("initialize phone");
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind coordinator");
        let endpoint = listener.local_addr().expect("coordinator endpoint");
        let invitation = desktop
            .create_invitation(
                endpoint,
                "vault-1".to_string(),
                super::super::protocol::test_compatibility(),
                unix_time_ms(),
            )
            .expect("create invitation");
        let (shutdown, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(server::serve_with_limits(
            listener.into(),
            limits,
            LoopbackPolicy::Allow,
            desktop.clone(),
            services,
            receiver,
        ));
        Self {
            _desktop_root: desktop_root,
            _phone_root: phone_root,
            desktop,
            phone,
            invitation,
            approvals,
            shutdown: Some(shutdown),
        }
    }

    pub(crate) async fn enroll(&self) {
        approving(
            &self.approvals,
            super::enroll(
                &self.phone,
                &self.invitation,
                "Phone".to_string(),
                DeviceKind::Phone,
                &test_sync_device_key(),
                None,
            ),
        )
        .await
        .expect("enroll phone");
    }

    /// The app config directory of the phone, which holds its pairing state.
    pub(crate) fn phone_config_dir(&self) -> &Path {
        self._phone_root.path()
    }
}

impl Drop for LocalPair {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

pub(crate) const APPROVAL_POLL_INTERVAL: Duration = Duration::from_millis(5);

pub(crate) const APPROVAL_TEST_WAIT: Duration = Duration::from_secs(10);

/// Waits until a device asks the coordinator user for approval.
pub(crate) async fn wait_for_pending(approvals: &EnrollmentApprovals) -> PendingEnrollmentView {
    tokio::time::timeout(APPROVAL_TEST_WAIT, async {
        loop {
            if let Some(pending) = approvals.pending().expect("pending enrollment") {
                return pending;
            }
            tokio::time::sleep(APPROVAL_POLL_INTERVAL).await;
        }
    })
    .await
    .expect("a device waits for approval")
}

/// Runs an enrollment while the coordinator user approves every request that waits.
pub(crate) async fn approving<T>(
    approvals: &EnrollmentApprovals,
    enrollment: impl Future<Output = T>,
) -> T {
    let approver = approvals.clone();
    let task = tokio::spawn(async move {
        loop {
            let pending = wait_for_pending(&approver).await;
            let _ = approver.decide(&pending.request_id, EnrollmentDecision::Approved);
        }
    });
    let output = enrollment.await;
    task.abort();
    output
}

/// The sync device key test devices send when they enroll.
pub(crate) fn test_sync_device_key() -> ganbaru_sync_contracts::DevicePublicKey {
    ganbaru_sync_contracts::DevicePublicKey::from_bytes([3; 32])
}
