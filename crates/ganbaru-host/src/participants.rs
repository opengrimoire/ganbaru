//! What each service of a host does when a vault transition pauses and resumes it.

use crate::composed::Composed;
#[cfg(not(target_os = "ios"))]
use ganbaru_distractions_services::service::DistractionsService;
use ganbaru_focus_services::FocusService;
#[cfg(not(target_os = "ios"))]
use ganbaru_music_services::session::MusicService;
use ganbaru_peers::sync;
use ganbaru_vault::participants::TransitionParticipant;
use ganbaru_vault::preferences::PreferencesState;
use ganbaru_vault::transition_order::TransitionOwner;
use std::sync::Arc;

/// What `owner` does around a vault transition. A service that did not start has
/// nothing to pause.
pub(crate) fn participant(
    owner: TransitionOwner,
    services: &Composed,
    preferences: &Arc<PreferencesState>,
) -> TransitionParticipant {
    match owner {
        TransitionOwner::Preferences => {
            let preferences = Arc::clone(preferences);
            TransitionParticipant::default().on_resume(move || {
                preferences.reset();
                Ok(())
            })
        }
        #[cfg(desktop)]
        TransitionOwner::ChatTerminals => {
            let services = services.clone();
            ganbaru_chat_services::terminal::transition_participant(move || {
                services.chat().map(|runs| runs.workspaces().clone())
            })
        }
        TransitionOwner::Sync => sync_participant(services),
        TransitionOwner::Focus => {
            let (pausing, resuming) = (services.clone(), services.clone());
            TransitionParticipant::default()
                .on_pause(move || {
                    let services = pausing.clone();
                    async move {
                        match services.focus() {
                            Some(focus) => focus
                                .stop_for_vault_replacement()
                                .await
                                .map_err(background_pause_error),
                            None => Ok(()),
                        }
                    }
                })
                .on_resume(move || {
                    resuming
                        .focus()
                        .map_or(Ok(()), FocusService::resume_after_vault_replacement)
                })
        }
        #[cfg(not(target_os = "ios"))]
        TransitionOwner::Music => {
            let (pausing, resuming) = (services.clone(), services.clone());
            TransitionParticipant::default()
                .on_pause(move || {
                    let services = pausing.clone();
                    async move {
                        match services.music() {
                            Some(music) => music.stop_for_vault_replacement().await,
                            None => Ok(()),
                        }
                    }
                })
                .on_resume(move || {
                    resuming
                        .music()
                        .map_or(Ok(()), MusicService::resume_after_vault_replacement)
                })
        }
        #[cfg(not(target_os = "ios"))]
        TransitionOwner::Distractions => {
            let (pausing, resuming) = (services.clone(), services.clone());
            TransitionParticipant::default()
                .on_pause(move || {
                    let services = pausing.clone();
                    async move {
                        match services.distractions() {
                            Some(distractions) => distractions
                                .stop_for_vault_replacement()
                                .await
                                .map_err(background_pause_error),
                            None => Ok(()),
                        }
                    }
                })
                .on_resume(move || {
                    resuming
                        .distractions()
                        .map_or(Ok(()), DistractionsService::resume_after_vault_replacement)
                })
        }
        #[cfg(desktop)]
        TransitionOwner::LanCoordinator => {
            let services = services.clone();
            TransitionParticipant::default().on_resume(move || {
                services.resume_coordinator();
                Ok(())
            })
        }
        #[cfg(target_os = "ios")]
        TransitionOwner::Music | TransitionOwner::Distractions => TransitionParticipant::default(),
    }
}

/// On Android, Focus and the distraction blocker also stop a background service of the system.
fn background_pause_error(error: String) -> String {
    if cfg!(target_os = "android") {
        format!("Android background service did not pause for the vault change: {error}")
    } else {
        error
    }
}

/// Scheduled messages pause and resume together with sync. Sync also seals the changes made
/// before the pause, once nothing else can write.
fn sync_participant(services: &Composed) -> TransitionParticipant {
    let (planning, pausing, resuming) = (services.clone(), services.clone(), services.clone());
    TransitionParticipant::default()
        .plan_closed_work(move || {
            let peers = planning.sync().cloned();
            let plan = peers.as_ref().and_then(sync::quiesced_sync);
            Box::new(move || {
                Box::pin(async move {
                    if let Some(peers) = peers {
                        sync::seal_quiesced(&peers, plan).await;
                    }
                })
            })
        })
        .on_pause(move || {
            let services = pausing.clone();
            async move {
                let ((), sync) = tokio::join!(services.pause_timers(), async {
                    match services.sync() {
                        Some(peers) => sync::stop_for_vault_replacement(peers).await,
                        None => Ok(()),
                    }
                });
                sync
            }
        })
        .on_resume(move || {
            resuming.resume_timers();
            match resuming.sync() {
                Some(peers) if resuming.started() => sync::resume_after_vault_replacement(peers),
                _ => Ok(()),
            }
        })
}
