//! What each native owner does when a vault transition pauses and resumes it.

use crate::peers::try_sync;
use crate::vault::participants::{TransitionParticipant, TransitionParticipants};
use crate::vault::preferences::PreferencesState;
use crate::vault::transition_order::TransitionOwner;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Registers every owner. Runs first during setup, because recovery and commands can start a
/// transition.
pub(super) fn register(app: &AppHandle) {
    app.manage(TransitionParticipants::new(|owner| participant(app, owner)));
}

fn participant(app: &AppHandle, owner: TransitionOwner) -> TransitionParticipant {
    let entry = TransitionParticipant::default();
    let (pausing, resuming) = (app.clone(), app.clone());
    match owner {
        TransitionOwner::Preferences => entry.on_resume(move || {
            if let Some(preferences) = resuming.try_state::<Arc<PreferencesState>>() {
                preferences.reset();
            }
            Ok(())
        }),
        #[cfg(desktop)]
        TransitionOwner::ChatTerminals => {
            let app = app.clone();
            crate::chat::terminal::transition_participant(move || {
                crate::chat::handles::try_runs(&app).map(|runs| runs.workspaces().clone())
            })
        }
        TransitionOwner::Sync => sync(app),
        TransitionOwner::Focus => entry
            .on_pause(move || {
                let app = pausing.clone();
                async move {
                    crate::pomodoro::stop_for_vault_replacement(&app)
                        .await
                        .map_err(guardian_pause_error)
                }
            })
            .on_resume(move || crate::pomodoro::resume_after_vault_replacement(&resuming)),
        TransitionOwner::Music => entry
            .on_pause(move || {
                let app = pausing.clone();
                async move { crate::music::session::stop_for_vault_replacement(&app).await }
            })
            .on_resume(move || crate::music::session::resume_after_vault_replacement(&resuming)),
        #[cfg(desktop)]
        TransitionOwner::Distractions => entry
            .on_pause(move || {
                let app = pausing.clone();
                async move { crate::distractions::runtime::stop_for_vault_replacement(&app).await }
            })
            .on_resume(move || {
                crate::distractions::runtime::resume_after_vault_replacement(&resuming)
            }),
        #[cfg(target_os = "android")]
        TransitionOwner::Distractions => entry
            .on_pause(move || {
                let app = pausing.clone();
                async move {
                    crate::distractions::android::runtime::stop_for_vault_replacement(&app)
                        .await
                        .map_err(guardian_pause_error)
                }
            })
            .on_resume(move || {
                crate::distractions::android::runtime::resume_after_vault_replacement(&resuming)
            }),
        #[cfg(target_os = "ios")]
        TransitionOwner::Distractions => entry,
        #[cfg(desktop)]
        TransitionOwner::LanCoordinator => entry.on_resume(move || {
            let app = resuming.clone();
            tauri::async_runtime::spawn(async move {
                let Some(peers) = try_sync(&app) else {
                    return;
                };
                if let Err(error) =
                    ganbaru_peers::sync::lan::start_desktop_when_reachable(peers).await
                {
                    eprintln!("sync coordinator is unavailable: {error}");
                }
            });
            Ok(())
        }),
    }
}

/// The timed work of the vault pauses and resumes together with sync. Sync also seals the changes
/// made before the pause, once nothing else can write.
fn sync(app: &AppHandle) -> TransitionParticipant {
    let (planning, pausing, resuming) = (app.clone(), app.clone(), app.clone());
    TransitionParticipant::default()
        .plan_closed_work(move || {
            let peers = try_sync(&planning).cloned();
            let plan = peers.as_ref().and_then(ganbaru_peers::sync::quiesced_sync);
            Box::new(move || {
                Box::pin(async move {
                    if let Some(peers) = peers {
                        ganbaru_peers::sync::seal_quiesced(&peers, plan).await;
                    }
                })
            })
        })
        .on_pause(move || {
            let app = pausing.clone();
            async move {
                let ((), sync) = tokio::join!(super::job_timers::pause(&app), async {
                    match try_sync(&app) {
                        Some(peers) => ganbaru_peers::sync::stop_for_vault_replacement(peers).await,
                        None => Ok(()),
                    }
                });
                sync
            }
        })
        .on_resume(move || {
            super::job_timers::resume(&resuming);
            try_sync(&resuming).map_or(Ok(()), ganbaru_peers::sync::resume_after_vault_replacement)
        })
}

/// Names a failed pause that depends on Android's Guardian process, so the join screen can explain
/// it; other platforms pause in process and keep the owner's error.
fn guardian_pause_error(error: String) -> String {
    if cfg!(target_os = "android") {
        format!("Android background service did not pause for the vault change: {error}")
    } else {
        error
    }
}
