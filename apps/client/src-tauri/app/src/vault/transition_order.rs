//! The order in which a vault transition pauses and resumes the native owners.

/// Work that a vault transition pauses, resumes, or both.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TransitionOwner {
    /// The cached portable preferences of the active vault.
    Preferences,
    /// Admission of new Chat terminals.
    #[cfg(desktop)]
    ChatTerminals,
    Sync,
    Focus,
    Music,
    Distractions,
    /// The LAN listener of the coordinator desktop.
    #[cfg(desktop)]
    LanCoordinator,
}

/// The managed write fence and the connection gate follow the last owner.
pub(crate) const PAUSE_ORDER: &[TransitionOwner] = &[
    #[cfg(desktop)]
    TransitionOwner::ChatTerminals,
    TransitionOwner::Sync,
    TransitionOwner::Focus,
    TransitionOwner::Music,
    TransitionOwner::Distractions,
];

/// Preferences reset before any owner reads the vault that is active now. The coordinator starts in
/// the background, so it never delays or fails a transition.
pub(crate) const RESUME_ORDER: &[TransitionOwner] = &[
    TransitionOwner::Preferences,
    TransitionOwner::Focus,
    TransitionOwner::Music,
    TransitionOwner::Distractions,
    TransitionOwner::Sync,
    #[cfg(desktop)]
    TransitionOwner::ChatTerminals,
    #[cfg(desktop)]
    TransitionOwner::LanCoordinator,
];

/// Pauses the owners in [`PAUSE_ORDER`] and stops at the first failure.
pub(crate) async fn pause_in_order<F, P>(pause: F) -> Result<(), String>
where
    F: Fn(TransitionOwner) -> P,
    P: Future<Output = Result<(), String>>,
{
    for owner in PAUSE_ORDER {
        pause(*owner).await?;
    }
    Ok(())
}

/// Resumes every owner in [`RESUME_ORDER`], also after a failure, and returns the first error.
pub(crate) fn resume_in_order(
    mut resume: impl FnMut(TransitionOwner) -> Result<(), String>,
) -> Result<(), String> {
    let mut result = Ok(());
    for owner in RESUME_ORDER {
        result = result.and(resume(*owner));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn owners_pause_in_the_recorded_order() {
        let paused = Mutex::new(Vec::new());
        pause_in_order(async |owner| {
            paused.lock().unwrap().push(owner);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(
            paused.into_inner().unwrap(),
            [
                TransitionOwner::ChatTerminals,
                TransitionOwner::Sync,
                TransitionOwner::Focus,
                TransitionOwner::Music,
                TransitionOwner::Distractions,
            ]
        );
    }

    #[tokio::test]
    async fn a_failed_pause_leaves_the_later_owners_running() {
        let paused = Mutex::new(Vec::new());
        let result = pause_in_order(async |owner| {
            paused.lock().unwrap().push(owner);
            if owner == TransitionOwner::Focus {
                Err("Focus did not drain".to_string())
            } else {
                Ok(())
            }
        })
        .await;
        assert_eq!(result.unwrap_err(), "Focus did not drain");
        assert_eq!(
            paused.into_inner().unwrap(),
            [
                TransitionOwner::ChatTerminals,
                TransitionOwner::Sync,
                TransitionOwner::Focus,
            ]
        );
    }

    #[test]
    fn every_owner_resumes_in_the_recorded_order_and_the_first_error_is_returned() {
        let mut resumed = Vec::new();
        let result = resume_in_order(|owner| {
            resumed.push(owner);
            match owner {
                TransitionOwner::Music => Err("Music stopped".to_string()),
                TransitionOwner::Sync => Err("sync stopped".to_string()),
                _ => Ok(()),
            }
        });
        assert_eq!(result.unwrap_err(), "Music stopped");
        assert_eq!(
            resumed,
            [
                TransitionOwner::Preferences,
                TransitionOwner::Focus,
                TransitionOwner::Music,
                TransitionOwner::Distractions,
                TransitionOwner::Sync,
                TransitionOwner::ChatTerminals,
                TransitionOwner::LanCoordinator,
            ]
        );
    }

    #[test]
    fn every_paused_owner_resumes() {
        for owner in PAUSE_ORDER {
            assert!(RESUME_ORDER.contains(owner), "{owner:?} stays paused");
        }
    }
}
