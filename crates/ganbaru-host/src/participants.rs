//! What each service of a host does when a vault transition pauses and resumes it.

use crate::composed::Composed;
use ganbaru_peers::sync;
use ganbaru_vault::participants::TransitionParticipant;
use ganbaru_vault::preferences::PreferencesState;
use ganbaru_vault::transition_order::TransitionOwner;
use std::sync::Arc;

/// What `owner` does around a vault transition. An owner this host does not compose does nothing.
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
        #[cfg(desktop)]
        TransitionOwner::LanCoordinator => {
            let services = services.clone();
            TransitionParticipant::default().on_resume(move || {
                services.resume_coordinator();
                Ok(())
            })
        }
        _ => TransitionParticipant::default(),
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
