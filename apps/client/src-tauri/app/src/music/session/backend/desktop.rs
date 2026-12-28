//! The desktop player, which decodes local files on its own worker.

use super::{BackendFuture, DeliveryAuthority, Failure, PlaybackBackend};
use crate::music::session::models::*;
use ganbaru_music_player::{
    MediaPlayerError, MediaPlayerState, PlayerStatus, apply_session_effect, session_snapshot,
};
use std::sync::Arc;

/// Plays local files on the audio output of this computer.
#[derive(Default)]
pub(crate) struct DesktopPlayback(Arc<MediaPlayerState>);

impl From<MediaPlayerError> for Failure {
    fn from(error: MediaPlayerError) -> Self {
        if error.is_source_failure() {
            Self::Source(error.message)
        } else {
            Self::Interrupted(error.message)
        }
    }
}

impl PlaybackBackend for DesktopPlayback {
    fn apply(
        &self,
        effect: SessionEffect,
        authority: DeliveryAuthority,
    ) -> BackendFuture<'_, Result<(), Failure>> {
        let player = Arc::clone(&self.0);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                apply_session_effect(&player, &effect, authority)
                    .map(|_| ())
                    .map_err(Failure::from)
            })
            .await
            .map_err(|error| Failure::Interrupted(error.to_string()))?
        })
    }

    fn observe(
        &self,
        session_id: &str,
        generation: u64,
        sequence: u64,
    ) -> BackendFuture<'_, Result<Option<SessionObservation>, String>> {
        let player = Arc::clone(&self.0);
        let session_id = session_id.to_string();
        Box::pin(async move {
            let snapshot = tokio::task::spawn_blocking(move || {
                session_snapshot(&player).map_err(|error| error.message)
            })
            .await
            .map_err(|error| error.to_string())??;
            let Some(source_identity) = snapshot.source_identity else {
                return Ok(None);
            };
            let status = match snapshot.status {
                PlayerStatus::Idle => SessionStatus::Idle,
                PlayerStatus::Ready => SessionStatus::Ready,
                PlayerStatus::Playing => SessionStatus::Playing,
                PlayerStatus::Paused => SessionStatus::Paused,
                PlayerStatus::Ended => SessionStatus::Ended,
                PlayerStatus::Error => SessionStatus::Error,
            };
            Ok(Some(SessionObservation {
                session_id,
                generation,
                sequence,
                source_identity,
                status,
                position_ms: snapshot.position_ms,
                duration_ms: snapshot.duration_ms,
                error: snapshot.error,
                ad: false,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_proven_source_failures_allow_failed_track_advancement() {
        for code in ["invalidSource", "decodeFailed"] {
            let failure = Failure::from(MediaPlayerError {
                code: code.into(),
                message: format!("context for {code}"),
            });
            assert!(failure.is_source_failure());
            assert_eq!(failure.to_string(), format!("context for {code}"));
        }
        for code in [
            "backendUnavailable",
            "audioDevice",
            "seekFailed",
            "backendThread",
            "backendBusy",
            "backendTimeout",
            "deliveryRevoked",
            "noPreparedSource",
            "unknown",
        ] {
            let failure = Failure::from(MediaPlayerError {
                code: code.into(),
                message: format!("context for {code}"),
            });
            assert!(!failure.is_source_failure(), "{code}");
            assert_eq!(failure.to_string(), format!("context for {code}"));
        }
    }
}
