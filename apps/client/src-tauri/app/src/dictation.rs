//! Dictation command adapters. Speech recognition lives in `ganbaru-dictation`; these commands
//! connect it to a microphone or a recording and to the webview that shows the words.
//!
//! On Linux the app reads the microphone and decodes recordings itself, because WebKitGTK does
//! neither reliably. Elsewhere the webview does both and pushes the samples. They travel as base64
//! text on every platform, because Android IPC cannot carry raw request bodies. A dictation into
//! another app has no page of its own, so there the app reads the microphone on Windows too.
//!
//! The page also says which languages the user wants to dictate in, and the app downloads their
//! speech models.

use base64::{Engine as _, engine::general_purpose};
use ganbaru_dictation::{
    BYTES_PER_SECOND, Dictation, DictationError, DictationEvent, Dictations, DownloadState,
    Language, Listener, Settings, SpeechModel, SpeechModels, WantedModel,
};
use ganbaru_quick_notes::{QuickNoteRecordingError, QuickNoteRecordingFile};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tauri::ipc::Channel;
use tauri::plugin::TauriPlugin;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, Runtime, State, Webview};

#[cfg(desktop)]
pub mod anywhere;
mod source;

use source::Source;

/// Most audio one push carries, ten seconds.
const MAX_PUSH_BYTES: usize = BYTES_PER_SECOND * 10;

/// Folder of the downloaded speech models in the local data of the app.
const MODELS_FOLDER_NAME: &str = "speech-models";

/// The running dictations, and the webview each one belongs to. A dictation into other apps belongs
/// to none.
#[derive(Clone, Default)]
pub struct DictationSessions {
    running: Dictations<Source>,
    owners: Arc<Mutex<HashMap<u64, String>>>,
}

impl DictationSessions {
    fn own(&self, session: u64, webview: String) {
        self.owners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(session, webview);
    }

    fn disown(&self, session: u64) {
        self.owners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&session);
    }

    /// Stops the dictations of a webview whose page is gone, so no microphone stays open for it.
    fn release_webview(&self, label: &str) {
        let released: Vec<u64> = self
            .owners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extract_if(|_, owner| owner == label)
            .map(|(session, _)| session)
            .collect();
        for session in released {
            self.running.cancel(session);
        }
    }
}

/// The page of each webview that follows the wanted speech models. A channel reaches the page on
/// every platform; the Android page cannot hear global events.
#[derive(Clone, Default)]
pub struct ModelPages(Arc<Mutex<HashMap<String, Channel<Vec<WantedModel>>>>>);

impl ModelPages {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Channel<Vec<WantedModel>>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reports to the page that `webview` shows now, in place of an earlier one.
    fn follow(&self, webview: String, page: Channel<Vec<WantedModel>>) {
        self.lock().insert(webview, page);
    }

    fn forget(&self, webview: &str) {
        self.lock().remove(webview);
    }

    /// Tells every page how far the wanted models are, and forgets the pages that cannot hear it.
    fn tell(&self, models: &[WantedModel]) {
        self.lock()
            .retain(|webview, page| match page.send(models.to_vec()) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("[dictation] telling {webview} about the models: {error}");
                    false
                }
            });
    }
}

/// Keeps the sessions, and ends the ones of a webview that loads another page or closes.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("app-dictation")
        .setup(|app, _api| {
            app.manage(DictationSessions::default());
            let pages = ModelPages::default();
            app.manage(pages.clone());
            app.manage(SpeechModels::new(
                app.path().app_local_data_dir()?.join(MODELS_FOLDER_NAME),
                Box::new(move |models| pages.tell(&models)),
            ));
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app.manage(anywhere::AnywhereDictation::default());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                release(webview.app_handle(), webview.label());
            }
        })
        .on_event(|app, event| match event {
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } => release(app, label),
            #[cfg(target_os = "linux")]
            tauri::RunEvent::Exit => {
                if let Some(dictation) = app.try_state::<anywhere::AnywhereDictation>() {
                    dictation.abort();
                }
            }
            // The end of a dictation needs this thread, so Windows cannot wait for it at the exit.
            // Windows takes back the keys and the microphone of a process that ended.
            _ => {}
        })
        .build()
}

fn release<R: Runtime>(app: &AppHandle<R>, label: &str) {
    if let Some(pages) = app.try_state::<ModelPages>() {
        pages.forget(label);
    }
    if let Some(sessions) = app.try_state::<DictationSessions>() {
        let (sessions, label) = (sessions.inner().clone(), label.to_owned());
        // Stopping a microphone can wait for its audio thread.
        tauri::async_runtime::spawn_blocking(move || sessions.release_webview(&label));
    }
}

/// Dictation outcomes the webview tells apart.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum DictationCommandError {
    /// This build has no recognizer, or the system lacks an audio component.
    Unavailable(String),
    /// Where the app opens no microphone itself, the page notices this.
    #[cfg_attr(not(any(target_os = "linux", target_os = "windows")), allow(dead_code))]
    NoMicrophone,
    /// The system refuses the microphone to the app.
    #[cfg_attr(not(any(target_os = "linux", target_os = "windows")), allow(dead_code))]
    Denied,
    /// The recording is not on this device.
    RecordingUnavailable,
    /// The session already ended.
    Ended,
    Failed(String),
}

impl From<DictationError> for DictationCommandError {
    fn from(error: DictationError) -> Self {
        match error {
            DictationError::Unavailable(detail) => Self::Unavailable(detail),
            DictationError::Ended => Self::Ended,
            DictationError::Failed(detail) => Self::Failed(detail),
        }
    }
}

impl From<QuickNoteRecordingError> for DictationCommandError {
    fn from(error: QuickNoteRecordingError) -> Self {
        match error {
            QuickNoteRecordingError::Unavailable => Self::RecordingUnavailable,
            QuickNoteRecordingError::Failed(detail) => Self::Failed(detail),
            other => Self::Failed(format!("{other:?}")),
        }
    }
}

/// What a session reports beside the recognized words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(not(any(target_os = "linux", target_os = "windows")), allow(dead_code))]
pub enum SessionEvent {
    /// Loudness of the microphone, between 0 and 1.
    Level { level: f32 },
    /// The microphone stopped delivering audio.
    MicrophoneLost,
    /// Another dictation took the place of this one. Nothing follows.
    Replaced,
}

/// Everything a session reports to whoever shows its words.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum SessionMessage {
    Recognition(DictationEvent),
    Session(SessionEvent),
}

/// Receives the messages of a session.
type Report = Arc<dyn Fn(SessionMessage) + Send + Sync>;

/// Reports to a page. A page that went away releases its sessions when it unloads.
fn report_to(page: Channel<SessionMessage>) -> Report {
    Arc::new(move |message| {
        let _ = page.send(message);
    })
}

/// A speech model that the user can choose languages of.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferedModel {
    languages: Vec<Language>,
    /// `null` for the model that comes with the app.
    download_bytes: Option<u64>,
    /// `null` for the model that comes with the app and for one that nobody wants.
    state: Option<DownloadState>,
}

/// Every speech model, the one that comes with the app first. From now on, `on_change` hears the
/// wanted models whenever one of them changes.
#[tauri::command]
pub async fn dictation_models<R: Runtime>(
    webview: Webview<R>,
    pages: State<'_, ModelPages>,
    models: State<'_, SpeechModels>,
    on_change: Channel<Vec<WantedModel>>,
) -> Result<Vec<OfferedModel>, DictationCommandError> {
    pages.follow(webview.label().to_owned(), on_change);
    let models = models.inner().clone();
    blocking(move || Ok(offered_models(&models.wanted()))).await
}

fn offered_models(wanted: &[WantedModel]) -> Vec<OfferedModel> {
    SpeechModel::all()
        .map(|model| {
            let languages: Vec<Language> = Language::of(model).collect();
            OfferedModel {
                state: wanted
                    .iter()
                    .find(|wanted| wanted.languages == languages)
                    .map(|wanted| wanted.state),
                download_bytes: (!model.is_included()).then_some(model.download_bytes),
                languages,
            }
        })
        .collect()
}

/// Downloads the speech models of `languages` that this device misses, and removes the other
/// downloaded ones. The pages hear the result, also when nothing changes.
#[tauri::command]
pub async fn dictation_want_languages(
    models: State<'_, SpeechModels>,
    languages: Vec<Language>,
) -> Result<(), DictationCommandError> {
    let models = models.inner().clone();
    blocking(move || {
        models.want(&languages);
        Ok(())
    })
    .await
}

/// A live session that started.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationStarted {
    session: u64,
    /// The name of the microphone the app reads, `null` when the webview pushes the audio.
    input: Option<String>,
    /// Whether the webview has to push the audio.
    needs_audio: bool,
}

/// Starts to hear a person who speaks one of `languages`, most likely the first, and streams the
/// words to `on_event`. Another live session stops.
#[tauri::command]
pub async fn dictation_start<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    state: State<'_, DictationSessions>,
    languages: Vec<Language>,
    input_id: Option<String>,
    on_event: Channel<SessionMessage>,
) -> Result<DictationStarted, DictationCommandError> {
    let recognizer = source::recognizer(&app).await?;
    let models = app.state::<SpeechModels>().inner().clone();
    let sessions = state.inner().clone();
    let label = webview.label().to_owned();
    let report = report_to(on_event);
    blocking(move || {
        let (session, dictation) = begin(
            &sessions,
            recognizer,
            Settings::live(models.usable(languages)),
            Some(label),
            &report,
        )?;
        match source::microphone(input_id.as_deref(), dictation, report) {
            Ok(Some((microphone, input))) => {
                sessions.running.attach(session, microphone);
                Ok(DictationStarted {
                    session,
                    input,
                    needs_audio: false,
                })
            }
            Ok(None) => Ok(DictationStarted {
                session,
                input: None,
                needs_audio: true,
            }),
            Err(error) => {
                sessions.disown(session);
                sessions.running.cancel(session);
                Err(error)
            }
        }
    })
    .await
}

/// A recording that is being recognized.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionStarted {
    session: u64,
    /// Whether the webview has to push the audio of the recording and finish the session.
    needs_audio: bool,
}

/// Starts to recognize a Quick note recording of speech in one of `languages`, most likely the
/// first, and streams the words to `on_event`. Another transcription stops.
#[tauri::command]
pub async fn dictation_transcribe<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    state: State<'_, DictationSessions>,
    languages: Vec<Language>,
    file: QuickNoteRecordingFile,
    on_event: Channel<SessionMessage>,
) -> Result<TranscriptionStarted, DictationCommandError> {
    let recognizer = source::recognizer(&app).await?;
    let models = app.state::<SpeechModels>().inner().clone();
    let vault = crate::vault::active_vault_path(&app).map_err(DictationCommandError::Failed)?;
    let sessions = state.inner().clone();
    let label = webview.label().to_owned();
    let report = report_to(on_event);
    blocking(move || {
        let recording = source::Recording::open(&vault, &file)?;
        let (session, dictation) = begin(
            &sessions,
            recognizer,
            Settings::recording(models.usable(languages)),
            Some(label),
            &report,
        )?;
        let running = sessions.running.clone();
        let needs_audio = !recording.read(dictation, move |result| {
            let result = result.and_then(|()| Ok(running.finish(session)?));
            if let Err(DictationCommandError::Failed(message)) = result {
                sessions.disown(session);
                // A session that ended meanwhile already reported why.
                if sessions.running.cancel(session) {
                    report(SessionMessage::Recognition(DictationEvent::Failed {
                        message,
                    }));
                }
            }
        })?;
        Ok(TranscriptionStarted {
            session,
            needs_audio,
        })
    })
    .await
}

/// Sends 16 kHz mono signed 16-bit little-endian audio, as base64 text, to a session. Resolves when
/// the recognizer has room for more, so a caller that waits never queues without bound.
#[tauri::command]
pub async fn dictation_push(
    state: State<'_, DictationSessions>,
    session: u64,
    audio: String,
) -> Result<(), DictationCommandError> {
    let audio = decode_audio(&audio)?;
    let running = state.running.clone();
    blocking(move || Ok(running.push(session, &audio)?)).await
}

/// Hears the current sentence again and everything after it in `language`, and stops to look for
/// the language.
#[tauri::command]
pub async fn dictation_set_language(
    state: State<'_, DictationSessions>,
    session: u64,
    language: Language,
) -> Result<(), DictationCommandError> {
    let running = state.running.clone();
    blocking(move || Ok(running.set_language(session, language)?)).await
}

/// Stops the microphone of a session. The last words and a `finished` event follow.
#[tauri::command]
pub async fn dictation_finish(
    state: State<'_, DictationSessions>,
    session: u64,
) -> Result<(), DictationCommandError> {
    let running = state.running.clone();
    blocking(move || Ok(running.finish(session)?)).await
}

/// Stops a session at once. A session that already ended is not an error.
#[tauri::command]
pub async fn dictation_cancel(
    state: State<'_, DictationSessions>,
    session: u64,
) -> Result<(), DictationCommandError> {
    let sessions = state.inner().clone();
    blocking(move || {
        sessions.disown(session);
        sessions.running.cancel(session);
        Ok(())
    })
    .await
}

/// Starts a session that reports to `report` and ends with the webview `owner`, when it has one.
fn begin(
    sessions: &DictationSessions,
    recognizer: ganbaru_dictation::Recognizer,
    settings: Settings,
    owner: Option<String>,
    report: &Report,
) -> Result<(u64, Arc<Dictation>), DictationCommandError> {
    let mut owned = None;
    let started = sessions.running.begin(recognizer, settings, |session| {
        if let Some(owner) = owner {
            sessions.own(session, owner);
        }
        owned = Some(session);
        let (events, replaced) = (Arc::clone(report), Arc::clone(report));
        let (ended, stopped) = (sessions.clone(), sessions.clone());
        Listener {
            events: Box::new(move |event| {
                match event {
                    DictationEvent::Ready { confined: false } if cfg!(target_os = "linux") => {
                        eprintln!("[dictation] the kernel does not confine the speech recognizer");
                    }
                    DictationEvent::Finished | DictationEvent::Failed { .. } => {
                        ended.disown(session);
                    }
                    _ => {}
                }
                events(SessionMessage::Recognition(event));
            }),
            replaced: Box::new(move || {
                stopped.disown(session);
                replaced(SessionMessage::Session(SessionEvent::Replaced));
            }),
        }
    });
    if let (Err(_), Some(session)) = (&started, owned) {
        sessions.disown(session);
    }
    Ok(started?)
}

fn decode_audio(audio: &str) -> Result<Vec<u8>, DictationCommandError> {
    let invalid = |reason: &str| DictationCommandError::Failed(format!("dictation audio {reason}"));
    if audio.len() > MAX_PUSH_BYTES.div_ceil(3) * 4 {
        return Err(invalid("is too long for one message"));
    }
    let bytes = general_purpose::STANDARD
        .decode(audio)
        .map_err(|_| invalid("is not base64 text"))?;
    if !bytes.len().is_multiple_of(2) {
        return Err(invalid("ends inside a sample"));
    }
    Ok(bytes)
}

/// Runs audio state changes and waits off the async executor.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DictationCommandError> + Send + 'static,
) -> Result<T, DictationCommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| DictationCommandError::Failed(format!("dictation task: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_keep_their_wire_shape() {
        let cases = [
            (
                SessionMessage::Recognition(DictationEvent::Finished),
                serde_json::json!({ "kind": "finished" }),
            ),
            (
                SessionMessage::Session(SessionEvent::Level { level: 0.5 }),
                serde_json::json!({ "kind": "level", "level": 0.5 }),
            ),
            (
                SessionMessage::Session(SessionEvent::MicrophoneLost),
                serde_json::json!({ "kind": "microphoneLost" }),
            ),
            (
                SessionMessage::Session(SessionEvent::Replaced),
                serde_json::json!({ "kind": "replaced" }),
            ),
        ];
        for (message, expected) in cases {
            assert_eq!(
                serde_json::to_value(&message).expect("serializes"),
                expected
            );
        }
    }

    #[test]
    fn the_included_model_comes_first_and_only_wanted_models_have_a_state() {
        let french = Language::from_code("fr").expect("is a language");
        let wanted = WantedModel {
            languages: Language::of(french.model()).collect(),
            state: DownloadState::Downloading { percent: 40 },
        };
        let models = serde_json::to_value(offered_models(&[wanted])).expect("serializes");
        assert_eq!(
            models[0],
            serde_json::json!({
                "languages": ["en", "es", "it", "pt"],
                "downloadBytes": null,
                "state": null,
            })
        );
        for model in &models.as_array().expect("is a list")[1..] {
            assert!(model["downloadBytes"].is_u64());
            let state = if model["languages"][0] == "fr" {
                serde_json::json!({ "kind": "downloading", "percent": 40 })
            } else {
                serde_json::Value::Null
            };
            assert_eq!(model["state"], state);
        }
    }

    #[test]
    fn only_the_latest_page_of_an_open_webview_hears_about_the_models() {
        fn page(
            heard: &Arc<Mutex<Vec<&'static str>>>,
            name: &'static str,
        ) -> Channel<Vec<WantedModel>> {
            let heard = heard.clone();
            Channel::new(move |_| {
                heard.lock().expect("is not poisoned").push(name);
                if name == "gone" {
                    return Err(tauri::Error::WebviewNotFound);
                }
                Ok(())
            })
        }
        let heard = Arc::new(Mutex::new(Vec::new()));
        let pages = ModelPages::default();
        pages.follow("main".into(), page(&heard, "earlier"));
        pages.follow("main".into(), page(&heard, "latest"));
        pages.follow("closed".into(), page(&heard, "closed"));
        pages.follow("gone".into(), page(&heard, "gone"));
        pages.forget("closed");
        pages.tell(&[]);
        pages.tell(&[]);
        let mut heard = heard.lock().expect("is not poisoned").clone();
        heard.sort_unstable();
        assert_eq!(heard, ["gone", "latest", "latest"]);
    }

    #[test]
    fn errors_keep_their_codes() {
        let cases = [
            (
                DictationCommandError::NoMicrophone,
                serde_json::json!({ "code": "no_microphone" }),
            ),
            (
                DictationCommandError::Denied,
                serde_json::json!({ "code": "denied" }),
            ),
            (
                DictationCommandError::from(DictationError::Ended),
                serde_json::json!({ "code": "ended" }),
            ),
            (
                DictationCommandError::from(QuickNoteRecordingError::Unavailable),
                serde_json::json!({ "code": "recording_unavailable" }),
            ),
            (
                DictationCommandError::Unavailable("no models".into()),
                serde_json::json!({ "code": "unavailable", "message": "no models" }),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(serde_json::to_value(&error).expect("serializes"), expected);
        }
    }

    #[test]
    fn pushed_audio_is_whole_samples_of_a_bounded_length() {
        assert_eq!(decode_audio("AAEC/w=="), Ok(vec![0, 1, 2, 255]));
        for refused in ["AAEC", "%%%%"] {
            assert!(decode_audio(refused).is_err(), "{refused}");
        }
        let long = general_purpose::STANDARD.encode(vec![0_u8; MAX_PUSH_BYTES + 4]);
        assert!(decode_audio(&long).is_err());
    }
}
