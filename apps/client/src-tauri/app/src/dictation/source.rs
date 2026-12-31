//! Where the audio of a dictation comes from, and where its recognizer runs, on each platform.

use super::{DictationCommandError, Report};
use ganbaru_dictation::{Dictation, Recognizer, SpeechModels};
use ganbaru_quick_notes::QuickNoteRecordingFile;
use ganbaru_quick_notes::recordings;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub use ganbaru_voice_capture::SpeechCapture as Source;

/// The webview reads the microphone, so the app holds none.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub enum Source {}

/// The recognizer of this installation: a helper process on desktop.
#[cfg(not(target_os = "android"))]
#[allow(clippy::unused_async)]
pub async fn recognizer<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Recognizer, DictationCommandError> {
    Ok(Recognizer::installed(app.state::<SpeechModels>().folder())?)
}

/// The recognizer of this app: a thread that reads the included models out of the installed
/// package.
#[cfg(target_os = "android")]
pub async fn recognizer<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Recognizer, DictationCommandError> {
    use ganbaru_dictation::{
        DETECTION_MODEL_FILE, SpeechModel, VOICE_MODEL_FILE,
        engine::{IncludedModels, ModelFiles},
    };
    use ganbaru_mobile_media::MobileMediaExt;

    let media = app.mobile_media();
    let mut locations = Vec::new();
    for file in [
        SpeechModel::included().file(),
        DETECTION_MODEL_FILE.into(),
        VOICE_MODEL_FILE.into(),
    ] {
        let location = media
            .asset_location(&file)
            .await
            .map_err(DictationCommandError::Unavailable)?;
        locations.push((file, location));
    }
    Ok(Recognizer::InProcess(ModelFiles {
        included: IncludedModels::Package(Arc::new(move |file| {
            let (_, location) = locations
                .iter()
                .find(|(name, _)| name == file)
                .ok_or_else(|| format!("the package has no model {file}"))?;
            location.read()
        })),
        downloads: app.state::<SpeechModels>().folder(),
    }))
}

/// Opens the microphone and feeds it to `dictation`. `requested` is the id of a microphone on
/// Linux and its name on Windows, where the ids of the webview mean nothing to the system.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn system_microphone(
    requested: Option<&str>,
    dictation: Arc<Dictation>,
    report: Report,
) -> Result<Source, DictationCommandError> {
    use super::{SessionEvent, SessionMessage};
    use ganbaru_voice_capture::CaptureEvent;

    Ok(Source::start(
        requested,
        Box::new(move |audio| dictation.push(audio).is_ok()),
        Arc::new(move |event| {
            let event = match event {
                CaptureEvent::Level { level, .. } => SessionEvent::Level { level },
                CaptureEvent::Failed => SessionEvent::MicrophoneLost,
            };
            report(SessionMessage::Session(event));
        }),
    )?)
}

/// Opens the microphone for a page and feeds it to `dictation`, and returns it with its name.
#[cfg(target_os = "linux")]
pub fn microphone(
    requested: Option<&str>,
    dictation: Arc<Dictation>,
    report: Report,
) -> Result<Option<(Source, Option<String>)>, DictationCommandError> {
    let capture = system_microphone(requested, dictation, report)?;
    let input = capture.input().map(|input| input.label.clone());
    Ok(Some((capture, input)))
}

/// The page reads the microphone on this platform.
#[cfg(not(target_os = "linux"))]
#[allow(clippy::unnecessary_wraps, clippy::needless_pass_by_value)]
pub fn microphone(
    _requested: Option<&str>,
    _dictation: Arc<Dictation>,
    _report: Report,
) -> Result<Option<(Source, Option<String>)>, DictationCommandError> {
    Ok(None)
}

/// A stored recording that is on this device and unchanged.
pub struct Recording {
    #[cfg(target_os = "linux")]
    path: std::path::PathBuf,
}

impl Recording {
    /// Checks the recording before a session starts for it.
    pub fn open(
        vault: &Path,
        file: &QuickNoteRecordingFile,
    ) -> Result<Self, DictationCommandError> {
        recordings::read_recording(vault, file)?;
        Ok(Self {
            #[cfg(target_os = "linux")]
            path: recordings::recording_path(vault, file)?,
        })
    }

    /// Feeds the recording to `dictation` on a thread, and calls `done` at its end. Returns `false`
    /// where the webview decodes the recording and pushes its audio.
    #[cfg(target_os = "linux")]
    pub fn read(
        self,
        dictation: Arc<Dictation>,
        done: impl FnOnce(Result<(), DictationCommandError>) + Send + 'static,
    ) -> Result<bool, DictationCommandError> {
        std::thread::Builder::new()
            .name("dictation-recording".into())
            .spawn(move || {
                let result = ganbaru_voice_capture::decode_speech(
                    &self.path,
                    Box::new(move |audio| dictation.push(audio).is_ok()),
                );
                done(result.map_err(DictationCommandError::from));
            })
            .map_err(|error| {
                DictationCommandError::Failed(format!("start reading the recording: {error}"))
            })?;
        Ok(true)
    }

    #[cfg(not(target_os = "linux"))]
    #[allow(clippy::unnecessary_wraps, clippy::unused_self)]
    pub fn read(
        self,
        _dictation: Arc<Dictation>,
        _done: impl FnOnce(Result<(), DictationCommandError>) + Send + 'static,
    ) -> Result<bool, DictationCommandError> {
        Ok(false)
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl From<ganbaru_voice_capture::CaptureError> for DictationCommandError {
    fn from(error: ganbaru_voice_capture::CaptureError) -> Self {
        use ganbaru_voice_capture::CaptureError;
        match error {
            CaptureError::Unavailable(detail) => Self::Unavailable(detail),
            CaptureError::NoMicrophone => Self::NoMicrophone,
            CaptureError::Denied => Self::Denied,
            CaptureError::TooLarge => Self::Failed("the audio is too long".into()),
            CaptureError::Failed(detail) => Self::Failed(detail),
        }
    }
}
