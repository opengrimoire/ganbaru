//! The distraction owner of one app: what it is built from, and what callers may ask of it.

#[cfg(target_os = "android")]
use super::android::{self, Guardian, NotificationCopy, runtime as owner};
#[cfg(desktop)]
use super::{
    limits_read::UsageProjection,
    notices::{ClosedAppDelivery, ClosedAppNotice},
    runtime as owner, state_files,
};
#[cfg(desktop)]
use ganbaru_pomodoro::CommittedFocusEffect;
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_vault::access::VaultAccess;
#[cfg(desktop)]
use std::path::PathBuf;
use std::sync::Arc;

/// What the distraction owner needs from the app around it.
pub struct DistractionsHost {
    pub vault: VaultAccess,
    /// The accepted Focus phase that phase blocking follows.
    pub phases: SharedFocusPhases,
    /// Tells the person that an app was closed.
    #[cfg(desktop)]
    pub closed_app: ClosedAppDelivery,
    /// The independent Android observer that enforces the published rules.
    #[cfg(target_os = "android")]
    pub guardian: Arc<dyn Guardian>,
}

/// The one distraction owner of an app. Clones share it.
#[derive(Clone)]
pub struct DistractionsService(Arc<ServiceState>);

struct ServiceState {
    host: DistractionsHost,
    #[cfg(desktop)]
    runtime: owner::RuntimeState,
    #[cfg(target_os = "android")]
    runtime: Arc<owner::Control>,
}

impl DistractionsService {
    /// Builds the owner and starts its observation or publication loop on the vault runtime.
    pub fn start(host: DistractionsHost) -> Self {
        #[cfg(desktop)]
        {
            let (runtime, requests) = owner::state();
            let service = Self(Arc::new(ServiceState { host, runtime }));
            owner::start(&service, requests);
            service
        }
        #[cfg(target_os = "android")]
        {
            let runtime = owner::state();
            let service = Self(Arc::new(ServiceState { host, runtime }));
            owner::start(service.clone());
            service
        }
        #[cfg(not(any(desktop, target_os = "android")))]
        Self(Arc::new(ServiceState { host }))
    }

    pub fn vault(&self) -> &VaultAccess {
        &self.0.host.vault
    }

    /// Drains the accepted work and freezes the owner before a vault transition.
    #[cfg(any(desktop, target_os = "android"))]
    pub async fn stop_for_vault_replacement(&self) -> Result<(), String> {
        owner::stop_for_vault_replacement(self).await
    }

    /// Starts again from the vault that is active after a transition.
    #[cfg(any(desktop, target_os = "android"))]
    pub fn resume_after_vault_replacement(&self) -> Result<(), String> {
        owner::resume_after_vault_replacement(self)
    }
}

#[cfg(desktop)]
impl DistractionsService {
    pub(super) fn phases(&self) -> &SharedFocusPhases {
        &self.0.host.phases
    }

    pub(super) fn runtime_state(&self) -> &owner::RuntimeState {
        &self.0.runtime
    }

    pub(super) fn closed_app(&self, notice: ClosedAppNotice) {
        (self.0.host.closed_app)(notice);
    }

    /// The SQLite file of the active vault.
    pub(super) fn database_path(&self) -> Result<PathBuf, String> {
        Ok(ganbaru_vault::database_path(&self.vault().vault_path()?))
    }

    /// The owner's last accepted projection, while it is fresh.
    pub fn usage_projection(&self) -> Result<UsageProjection, String> {
        owner::usage_projection(self)
    }

    /// The generation a publication must still hold when it lands.
    pub fn capture_publication_generation(&self) -> u64 {
        owner::capture_publication_generation(self)
    }

    /// Publishes the accepted Focus phase to browser and desktop enforcement. Blocks on file
    /// writes. A newer phase or generation refuses it.
    pub fn publish_committed_focus(
        &self,
        effect: &CommittedFocusEffect,
        generation: u64,
        now_ms: i64,
    ) -> Result<(), String> {
        state_files::publish_committed_focus(self, effect, generation, now_ms)
    }

    /// Ends enforcement and the owner for good. Usage that was observed is saved first.
    ///
    /// # Errors
    ///
    /// Fails when the enforcement files stay or the observed usage was not saved.
    pub async fn stop(&self) -> Result<(), String> {
        owner::stop(self).await
    }

    /// Ends enforcement for the rest of this process and deletes the files that authorize it.
    pub fn stop_and_clear(&self) -> Result<(), String> {
        owner::stop_and_clear(self)
    }
}

#[cfg(target_os = "android")]
impl DistractionsService {
    pub(super) fn guardian(&self) -> &Arc<dyn Guardian> {
        &self.0.host.guardian
    }

    pub(super) fn control(&self) -> &Arc<owner::Control> {
        &self.0.runtime
    }

    /// Accept localized notification copy without accepting frontend rules, totals, clocks, or
    /// vault IDs.
    pub fn update_notification_copy(&self, copy: NotificationCopy) -> Result<(), String> {
        owner::update_copy(self, copy)
    }

    /// The last accepted, bounded usage projection.
    pub fn usage_projection(&self) -> Result<serde_json::Value, String> {
        owner::usage_projection(self)
    }

    /// The app came back to the foreground.
    pub fn resumed(&self) {
        owner::resumed(self);
    }

    /// Stops publication and keeps Guardian's independent background policy.
    pub fn stop(&self) {
        owner::stop(self);
    }

    /// Imports the whole bounded Guardian journal and flushes this device's usage totals.
    pub async fn drain_and_flush_usage(&self) -> Result<(), String> {
        android::drain_and_flush_usage(self).await
    }
}
