//! The dictations a process runs: one that hears a person, and one that reads a recording.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{
    Dictation, DictationError, DictationEvent, EventSink, Language, Mode, Recognizer, Settings,
};

/// Called when another dictation takes the place of this one.
pub type Replaced = Box<dyn FnOnce() + Send>;

/// Who hears about one session.
pub struct Listener {
    /// Receives what the recognizer reports.
    pub events: EventSink,
    /// Runs when a newer session of the same kind stops this one.
    pub replaced: Replaced,
}

struct Session<S> {
    id: u64,
    dictation: Arc<Dictation>,
    /// The microphone, when this process reads it. Dropping it stops it.
    source: Option<S>,
    replaced: Replaced,
}

impl<S> Session<S> {
    fn cancel(self) {
        // Ends a sender that waits for the recognizer, which stopping the source can wait for.
        self.dictation.cancel();
        drop(self.source);
    }
}

struct Slots<S> {
    live: Option<Session<S>>,
    recording: Option<Session<S>>,
}

impl<S> Slots<S> {
    fn of(&mut self, mode: Mode) -> &mut Option<Session<S>> {
        match mode {
            Mode::Live { .. } => &mut self.live,
            Mode::Recording => &mut self.recording,
        }
    }

    fn find(&mut self, id: u64) -> Option<&mut Session<S>> {
        [self.live.as_mut(), self.recording.as_mut()]
            .into_iter()
            .flatten()
            .find(|session| session.id == id)
    }

    fn take(&mut self, id: u64) -> Option<Session<S>> {
        [&mut self.live, &mut self.recording]
            .into_iter()
            .find_map(|slot| slot.take_if(|session| session.id == id))
    }
}

/// The running dictations, each addressed by its session id. `S` is the audio source this process
/// reads itself. Clones share the sessions.
pub struct Dictations<S> {
    next_id: Arc<AtomicU64>,
    slots: Arc<Mutex<Slots<S>>>,
}

impl<S> Clone for Dictations<S> {
    fn clone(&self) -> Self {
        Self {
            next_id: Arc::clone(&self.next_id),
            slots: Arc::clone(&self.slots),
        }
    }
}

impl<S> Default for Dictations<S> {
    fn default() -> Self {
        Self {
            next_id: Arc::default(),
            slots: Arc::new(Mutex::new(Slots {
                live: None,
                recording: None,
            })),
        }
    }
}

impl<S: Send + 'static> Dictations<S> {
    /// Starts a session and stops the one of the same kind that runs, even when the new one does
    /// not start. `listener` builds the receiver of the session with this id. The session ends by
    /// itself after its last event.
    ///
    /// # Errors
    ///
    /// Fails when the recognizer does not start.
    pub fn begin(
        &self,
        recognizer: Recognizer,
        settings: Settings,
        listener: impl FnOnce(u64) -> Listener,
    ) -> Result<(u64, Arc<Dictation>), DictationError> {
        // Its microphone is free before the next session opens one.
        let mode = settings.mode;
        let running = self.lock().of(mode).take();
        replace(running);

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let Listener {
            mut events,
            replaced,
        } = listener(id);
        let sessions = self.clone();
        let sink: EventSink = Box::new(move |event| {
            let last = matches!(
                event,
                DictationEvent::Finished | DictationEvent::Failed { .. }
            );
            if last {
                // The lock is free again before the source stops.
                let ended = sessions.lock().take(id);
                if let Some(ended) = ended {
                    ended.cancel();
                }
            }
            events(event);
        });
        // A session that fails at once waits here until it is in its slot.
        let mut slots = self.lock();
        let dictation = Arc::new(Dictation::start(recognizer, settings, sink)?);
        let raced = slots.of(mode).replace(Session {
            id,
            dictation: Arc::clone(&dictation),
            source: None,
            replaced,
        });
        drop(slots);
        replace(raced);
        Ok((id, dictation))
    }

    /// Gives a session the source that feeds it, so both end together. Returns `false` and stops
    /// the source when the session already ended.
    pub fn attach(&self, id: u64, source: S) -> bool {
        let mut slots = self.lock();
        if let Some(session) = slots.find(id) {
            session.source = Some(source);
            return true;
        }
        drop(slots);
        drop(source);
        false
    }

    /// Sends audio to a session. Waits when the recognizer is far behind.
    ///
    /// # Errors
    ///
    /// Fails when the session already ended.
    pub fn push(&self, id: u64, audio: &[u8]) -> Result<(), DictationError> {
        self.dictation(id)?.push(audio)
    }

    /// Hears the audio after this call in `language`.
    ///
    /// # Errors
    ///
    /// Fails when the session already ended.
    pub fn set_language(&self, id: u64, language: Language) -> Result<(), DictationError> {
        self.dictation(id)?.set_language(language)
    }

    /// Stops the source of a session and recognizes what it heard. The last words and
    /// [`DictationEvent::Finished`] follow.
    ///
    /// # Errors
    ///
    /// Fails when the session already ended.
    pub fn finish(&self, id: u64) -> Result<(), DictationError> {
        let (dictation, source) = {
            let mut slots = self.lock();
            let session = slots.find(id).ok_or(DictationError::Ended)?;
            (Arc::clone(&session.dictation), session.source.take())
        };
        drop(source);
        dictation.finish()
    }

    /// Stops a session at once, without further events. Returns `false` when it already ended.
    pub fn cancel(&self, id: u64) -> bool {
        let session = self.lock().take(id);
        let found = session.is_some();
        if let Some(session) = session {
            session.cancel();
        }
        found
    }

    fn dictation(&self, id: u64) -> Result<Arc<Dictation>, DictationError> {
        self.lock()
            .find(id)
            .map(|session| Arc::clone(&session.dictation))
            .ok_or(DictationError::Ended)
    }

    fn lock(&self) -> MutexGuard<'_, Slots<S>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn replace<S>(running: Option<Session<S>>) {
    if let Some(mut running) = running {
        let replaced = std::mem::replace(&mut running.replaced, Box::new(|| {}));
        running.cancel();
        replaced();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::dictation::tests::{PATIENCE, TestFolder, helper_script};
    use std::sync::mpsc::{self, Receiver};

    /// Tells the test when it is dropped.
    struct Source(mpsc::Sender<&'static str>);

    impl Drop for Source {
        fn drop(&mut self) {
            let _ = self.0.send("source stopped");
        }
    }

    struct Run {
        id: u64,
        events: Receiver<DictationEvent>,
        replaced: Receiver<()>,
        _folder: TestFolder,
    }

    /// Reads all audio, then finishes.
    const LISTENS: &str = r#"/usr/bin/wc -c > /dev/null; echo '{"kind":"finished"}'"#;

    fn begin(sessions: &Dictations<Source>, settings: Settings, script: &str) -> Run {
        let (recognizer, folder) = helper_script(script);
        let (event_sender, events) = mpsc::channel();
        let (replaced_sender, replaced) = mpsc::channel();
        let (id, _) = sessions
            .begin(recognizer, settings, |_| Listener {
                events: Box::new(move |event| {
                    let _ = event_sender.send(event);
                }),
                replaced: Box::new(move || {
                    let _ = replaced_sender.send(());
                }),
            })
            .expect("starts");
        Run {
            id,
            events,
            replaced,
            _folder: folder,
        }
    }

    #[test]
    fn finishing_stops_the_source_and_ends_the_session() {
        let sessions = Dictations::default();
        let run = begin(&sessions, Settings::live(vec![Language::ENGLISH]), LISTENS);
        let (sender, stopped) = mpsc::channel();
        assert!(sessions.attach(run.id, Source(sender)));
        sessions.push(run.id, &[0; 100]).expect("takes audio");
        sessions.finish(run.id).expect("finishes");
        assert_eq!(stopped.try_recv(), Ok("source stopped"));
        assert_eq!(
            run.events.recv_timeout(PATIENCE),
            Ok(DictationEvent::Finished)
        );
        assert_eq!(sessions.push(run.id, &[0; 100]), Err(DictationError::Ended));
        assert!(!sessions.cancel(run.id));
        assert!(run.replaced.try_recv().is_err());
    }

    #[test]
    fn another_live_session_stops_the_running_one_and_tells_it() {
        let sessions = Dictations::default();
        let first = begin(&sessions, Settings::live(vec![Language::ENGLISH]), LISTENS);
        let (sender, stopped) = mpsc::channel();
        assert!(sessions.attach(first.id, Source(sender)));
        let second = begin(&sessions, Settings::live(vec![Language::ENGLISH]), LISTENS);
        assert_eq!(stopped.try_recv(), Ok("source stopped"));
        assert_eq!(first.replaced.try_recv(), Ok(()));
        assert_ne!(first.id, second.id);
        assert!(sessions.cancel(second.id));
        assert!(first.events.recv_timeout(PATIENCE).is_err());
    }

    #[test]
    fn a_recording_and_live_speech_run_side_by_side() {
        let sessions = Dictations::default();
        let recording = begin(
            &sessions,
            Settings::recording(vec![Language::ENGLISH]),
            LISTENS,
        );
        let live = begin(&sessions, Settings::live(vec![Language::ENGLISH]), LISTENS);
        assert!(recording.replaced.try_recv().is_err());
        assert!(sessions.cancel(live.id));
        sessions.finish(recording.id).expect("finishes");
        assert_eq!(
            recording.events.recv_timeout(PATIENCE),
            Ok(DictationEvent::Finished)
        );
    }

    #[test]
    fn a_failure_stops_the_source() {
        let sessions = Dictations::default();
        let run = begin(&sessions, Settings::live(vec![Language::ENGLISH]), "exit 1");
        let (sender, stopped) = mpsc::channel();
        // The failure can come before or after the source; it stops in both orders.
        sessions.attach(run.id, Source(sender));
        assert_eq!(stopped.recv_timeout(PATIENCE), Ok("source stopped"));
        assert!(matches!(
            run.events.recv_timeout(PATIENCE),
            Ok(DictationEvent::Failed { .. })
        ));
    }
}
