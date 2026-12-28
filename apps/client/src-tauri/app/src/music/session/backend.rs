//! Platform effects contain playback mechanisms, never queue decisions.

use super::models::*;
use crate::vault::access::VaultAccess;
use std::{future::Future, pin::Pin, sync::Arc};

#[cfg(any(target_os = "android", test))]
pub(crate) mod delivery;
#[cfg(desktop)]
pub(crate) mod desktop;

/// Whether the committed state that produced an effect still allows it.
pub(crate) type DeliveryAuthority = Arc<dyn Fn() -> bool + Send + Sync>;

/// A call of a [`PlaybackBackend`] that runs until the player answers.
pub(crate) type BackendFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The native player of this device. It decodes what the session tells it to and decides nothing.
pub(crate) trait PlaybackBackend: Send + Sync {
    /// Applies one committed effect while `authority` allows it. On desktop, a local file in
    /// `effect` is already checked against the grants of this device.
    fn apply(
        &self,
        effect: SessionEffect,
        authority: DeliveryAuthority,
    ) -> BackendFuture<'_, Result<(), Failure>>;

    /// The state of the player, or `None` when it holds no source or reports by itself.
    fn observe(
        &self,
        session_id: &str,
        generation: u64,
        sequence: u64,
    ) -> BackendFuture<'_, Result<Option<SessionObservation>, String>>;

    /// Connects the platform service that plays music.
    #[cfg(target_os = "android")]
    fn attach(&self) -> BackendFuture<'_, Result<(), String>>;

    /// Whether the platform service runs.
    #[cfg(target_os = "android")]
    fn is_active(&self) -> BackendFuture<'_, Result<bool, String>>;

    /// Connects a stopped platform service again for explicit playback, and tells whether it had
    /// to.
    #[cfg(target_os = "android")]
    fn restart_for_play(&self) -> BackendFuture<'_, Result<bool, String>>;
}

/// Failed media and uncertain transport have different queue recovery semantics.
#[derive(Debug)]
pub(crate) enum Failure {
    #[cfg(any(desktop, test))]
    Source(String),
    Interrupted(String),
}

impl Failure {
    pub fn is_source_failure(&self) -> bool {
        match self {
            #[cfg(any(desktop, test))]
            Self::Source(_) => true,
            Self::Interrupted(_) => false,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(any(desktop, test))]
            Self::Source(message) => formatter.write_str(message),
            Self::Interrupted(message) => formatter.write_str(message),
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Interrupted(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::Interrupted(message.into())
    }
}

/// Applies effects only after durable transition success.
pub(super) async fn apply(
    vault: &VaultAccess,
    backend: &dyn PlaybackBackend,
    target: Option<SessionBackend>,
    effect: SessionEffect,
    authority: DeliveryAuthority,
) -> Result<(), Failure> {
    if target.is_some_and(|target| target != SessionBackend::NativeAudio) {
        // Their own channels carry the effect. Only the native decoder has to give way here.
        if matches!(effect, SessionEffect::Load { .. }) {
            let generation = effect_generation(&effect);
            backend
                .apply(SessionEffect::Stop { generation }, authority)
                .await?;
        }
        return Ok(());
    }
    #[cfg(desktop)]
    let effect = {
        let vault = vault.clone();
        tokio::task::spawn_blocking(move || {
            authorize_local_source(&vault, &effect)?;
            Ok::<_, Failure>(effect)
        })
        .await
        .map_err(|error| Failure::Interrupted(error.to_string()))??
    };
    #[cfg(mobile)]
    let _ = vault;
    backend.apply(effect, authority).await
}

/// Refuses a local file that no grant or root binding on this device covers. Every native
/// load passes here, so a webview queue, a restored checkpoint, or an automatic Focus context
/// cannot open a path the user never chose. A refusal skips the source like a missing file.
#[cfg(desktop)]
fn authorize_local_source(vault: &VaultAccess, effect: &SessionEffect) -> Result<(), Failure> {
    let Some(path) = local_file_to_authorize(effect) else {
        return Ok(());
    };
    crate::music::path_authority::authorize(
        vault,
        path,
        crate::music::path_authority::MusicPathKind::File,
    )
    .map(|_| ())
    .map_err(|error| Failure::Source(error.message().to_string()))
}

/// The local file a native effect would open. A local load without a path yields an empty
/// path, which no grant covers, rather than skipping the check.
#[cfg(any(desktop, test))]
fn local_file_to_authorize(effect: &SessionEffect) -> Option<&str> {
    let SessionEffect::Load { source, .. } = effect else {
        return None;
    };
    (source.kind == SourceKind::LocalFile).then(|| source.path.as_deref().unwrap_or_default())
}

pub(super) fn effect_generation(effect: &SessionEffect) -> u64 {
    match effect {
        SessionEffect::Load { generation, .. }
        | SessionEffect::Play { generation }
        | SessionEffect::Pause { generation }
        | SessionEffect::Stop { generation }
        | SessionEffect::Seek { generation, .. }
        | SessionEffect::Settings { generation, .. } => *generation,
    }
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    fn load(kind: SourceKind, path: Option<&str>) -> SessionEffect {
        SessionEffect::Load {
            session_id: "session".to_string(),
            generation: 3,
            source: Box::new(SessionSource {
                kind,
                identity: "source".to_string(),
                original_input: String::new(),
                title: "Track".to_string(),
                artist: None,
                album: None,
                path: path.map(str::to_string),
                artwork_path: None,
                video_id: None,
                track_id: None,
                image_id: None,
                start_ms: None,
                end_ms: None,
            }),
            backend: SessionBackend::NativeAudio,
            position_ms: 0,
            autoplay: true,
            volume: 1.0,
            muted: false,
            rate: 1.0,
        }
    }

    #[test]
    fn every_local_file_load_is_checked_against_the_music_grants() {
        assert_eq!(
            local_file_to_authorize(&load(SourceKind::LocalFile, Some("/music/a.flac"))),
            Some("/music/a.flac")
        );
        assert_eq!(
            local_file_to_authorize(&load(SourceKind::LocalFile, None)),
            Some(""),
            "a local load without a path still goes through the grant check"
        );
        assert_eq!(
            local_file_to_authorize(&load(SourceKind::YoutubeVideo, Some("/music/a.flac"))),
            None
        );
        assert_eq!(
            local_file_to_authorize(&SessionEffect::Play { generation: 3 }),
            None
        );
    }

    #[derive(Default)]
    struct RecordingBackend(std::sync::Mutex<Vec<SessionEffect>>);

    impl PlaybackBackend for RecordingBackend {
        fn apply(
            &self,
            effect: SessionEffect,
            _authority: DeliveryAuthority,
        ) -> BackendFuture<'_, Result<(), Failure>> {
            self.0.lock().unwrap().push(effect);
            Box::pin(async { Ok(()) })
        }

        fn observe(
            &self,
            _session_id: &str,
            _generation: u64,
            _sequence: u64,
        ) -> BackendFuture<'_, Result<Option<SessionObservation>, String>> {
            Box::pin(async { Ok(None) })
        }
    }

    #[tokio::test]
    async fn native_desktop_effects_are_authorized_before_the_player_applies_them() {
        let directory = ganbaru_vault::test_support::TestDirectory::new("music-backend");
        let track = directory.path().join("track.flac");
        std::fs::write(&track, b"audio").unwrap();
        let vault = VaultAccess::new(
            directory.path(),
            Default::default(),
            Default::default(),
            tokio::runtime::Handle::current(),
        );
        let backend = RecordingBackend::default();
        let refused = apply(
            &vault,
            &backend,
            Some(SessionBackend::NativeAudio),
            load(SourceKind::LocalFile, track.to_str()),
            Arc::new(|| true),
        )
        .await
        .unwrap_err();
        assert!(refused.is_source_failure());
        assert!(backend.0.lock().unwrap().is_empty());

        apply(
            &vault,
            &backend,
            Some(SessionBackend::NativeAudio),
            SessionEffect::Play { generation: 3 },
            Arc::new(|| true),
        )
        .await
        .unwrap();
        assert_eq!(backend.0.lock().unwrap().len(), 1);
    }
}
