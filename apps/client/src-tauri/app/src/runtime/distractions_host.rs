//! The app around the distraction owner: the notices it gives and the Android observer it drives.

#[cfg(target_os = "android")]
use ganbaru_distractions_services::android::{Guardian, PendingEvent};
#[cfg(desktop)]
use ganbaru_distractions_services::notices::ClosedAppNotice;
use ganbaru_distractions_services::service::{DistractionsHost, DistractionsService};
#[cfg(target_os = "android")]
use ganbaru_mobile_distractions::MobileDistractionsExt;
#[cfg(target_os = "android")]
use ganbaru_sync::domains::distractions::DeviceApp;
use tauri::{AppHandle, Manager};

/// Composes the distraction owner of this app and starts it.
pub(super) fn compose(app: &AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    let notified = app.clone();
    app.manage(DistractionsService::start(DistractionsHost {
        vault: crate::vault::access(app)?,
        phases: crate::focus_phase::of(app),
        #[cfg(desktop)]
        closed_app: Box::new(move |notice| deliver_closed_app(&notified, notice)),
        #[cfg(target_os = "android")]
        guardian: std::sync::Arc::new(GuardianPlugin(app.clone())),
    }));
    Ok(())
}

/// Shows the notice of an app that the distraction blocker closed.
#[cfg(desktop)]
fn deliver_closed_app(app: &AppHandle, notice: ClosedAppNotice) {
    use crate::notifications::desktop::{
        show_distractions_desktop_block_notification, show_distractions_desktop_limit_notification,
    };
    let sounds = app.state::<ganbaru_music_player::app_sounds::AppSoundState>();
    match notice.limit_name {
        Some(limit) => {
            show_distractions_desktop_limit_notification(
                app.clone(),
                notice.app_name,
                limit,
                sounds,
            );
        }
        None => {
            show_distractions_desktop_block_notification(app.clone(), notice.app_name, sounds);
        }
    }
}

/// The Guardian of the Android plugin.
#[cfg(target_os = "android")]
struct GuardianPlugin(AppHandle);

#[cfg(target_os = "android")]
impl Guardian for GuardianPlugin {
    fn invalidate_rules(&self) -> Result<(), String> {
        self.0.mobile_distractions().invalidate_rules()
    }

    fn apply_rules(&self, rules_json: &str) -> Result<(), String> {
        self.0.mobile_distractions().apply_rules(rules_json)
    }

    fn launchable_apps(&self) -> Result<Vec<DeviceApp>, String> {
        let apps = self.0.mobile_distractions().list_launchable_apps()?;
        Ok(apps
            .into_iter()
            .map(|app| DeviceApp {
                name: app.name,
                package_name: app.package_name,
            })
            .collect())
    }

    fn accounting_snapshot(&self, vault_id: &str) -> Result<String, String> {
        self.0.mobile_distractions().accounting_snapshot(vault_id)
    }

    fn pending_events(&self, vault_id: &str) -> Result<Vec<PendingEvent>, String> {
        let events = self.0.mobile_distractions().pending_events(vault_id)?;
        Ok(events
            .into_iter()
            .map(|event| PendingEvent {
                id: event.id,
                kind: event.kind,
                package_name: event.package_name,
                display_name: event.display_name,
                started_at_ms: event.started_at_ms,
                elapsed_seconds: event.elapsed_seconds,
                local_date: event.local_date,
                occurred_at_ms: event.occurred_at_ms,
                reason: event.reason,
                rule_id: event.rule_id,
                run_id: event.run_id,
                phase: event.phase,
                vault_id: event.vault_id,
            })
            .collect())
    }

    fn acknowledge_events(&self, ids: &[String]) -> Result<(), String> {
        self.0.mobile_distractions().acknowledge_events(ids)
    }
}
