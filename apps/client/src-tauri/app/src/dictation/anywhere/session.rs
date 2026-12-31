//! One dictation into the texts of other apps.

use super::AnywhereTexts;
use super::course::{Course, Problem, Step};
use crate::dictation::{
    DictationCommandError, DictationSessions, Report, SessionEvent, SessionMessage, begin, source,
};
use ganbaru_dictation::{DictationEvent, Language, Phrasing, Settings};
use ganbaru_system_typing::{Place, SystemTextInput, TypingError, TypingEvent};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How often the session looks at the clock when nothing happens.
const TICK: Duration = Duration::from_millis(100);

/// What reaches the thread of the session.
pub enum Signal {
    /// The user pressed the shortcut again.
    Stop,
    /// The app exits, so the input method of the user has to return at once.
    Abort,
    Heard(SessionMessage),
    Typing(TypingEvent),
}

/// What the user chose for the session.
pub struct Choices {
    pub language: Language,
    pub input_id: Option<String>,
    pub texts: AnywhereTexts,
}

/// Dictates until the user stops it, and tells the user why when it could not.
pub fn run(
    app: &AppHandle,
    choices: &Choices,
    sender: &Sender<Signal>,
    signals: &Receiver<Signal>,
) {
    let Err(problem) = dictate(app, choices, sender, signals) else {
        return;
    };
    let texts = &choices.texts;
    let message = match problem {
        Problem::NoText => &texts.no_text,
        Problem::Secret => &texts.secret,
        Problem::Unavailable => &texts.unavailable,
        Problem::NoMicrophone => &texts.no_microphone,
        Problem::MicrophoneLost => &texts.microphone_lost,
        Problem::Failed => &texts.failed,
    };
    crate::notifications::desktop::show_dictation_problem(&texts.title, message);
}

fn dictate(
    app: &AppHandle,
    choices: &Choices,
    sender: &Sender<Signal>,
    signals: &Receiver<Signal>,
) -> Result<(), Problem> {
    // A closed channel means the session ended, so nobody waits for the signal.
    let typing = sender.clone();
    let text = SystemTextInput::open(&choices.texts.title, move |event| {
        let _ = typing.send(Signal::Typing(event));
    })
    .map_err(|error| {
        eprintln!("[dictation] writing into other apps: {error}");
        match error {
            TypingError::Unavailable => Problem::Unavailable,
            TypingError::Failed(_) => Problem::Failed,
        }
    })?;
    let sessions = app.state::<DictationSessions>().inner().clone();
    let session = listen(app, &sessions, choices, sender).map_err(|error| {
        eprintln!("[dictation] listening for another app: {error:?}");
        match error {
            DictationCommandError::Unavailable(_) => Problem::Unavailable,
            DictationCommandError::NoMicrophone => Problem::NoMicrophone,
            _ => Problem::Failed,
        }
    })?;
    let result = Writing {
        text: &text,
        choices,
        phrasing: Phrasing::default(),
        course: Course::new(Instant::now()),
        status: None,
    }
    .follow(signals, || {
        // A session that already ended has reported it.
        let _ = sessions.running.finish(session);
    });
    sessions.running.cancel(session);
    result
}

/// Starts the recognizer and the microphone, and returns the session of both.
fn listen(
    app: &AppHandle,
    sessions: &DictationSessions,
    choices: &Choices,
    sender: &Sender<Signal>,
) -> Result<u64, DictationCommandError> {
    let recognizer = tauri::async_runtime::block_on(source::recognizer(app))?;
    let heard = sender.clone();
    let report: Report = Arc::new(move |message| {
        let _ = heard.send(Signal::Heard(message));
    });
    let settings = Settings::live(choices.language);
    let (session, dictation) = begin(sessions, recognizer, settings, None, &report)?;
    match source::microphone(choices.input_id.as_deref(), dictation, report) {
        Ok(microphone) => {
            if let Some((microphone, _)) = microphone {
                sessions.running.attach(session, microphone);
            }
            Ok(session)
        }
        Err(error) => {
            sessions.running.cancel(session);
            Err(error)
        }
    }
}

struct Writing<'a> {
    text: &'a SystemTextInput,
    choices: &'a Choices,
    phrasing: Phrasing,
    course: Course,
    /// The caret position and the status that stands beside it.
    status: Option<(u64, String)>,
}

impl Writing<'_> {
    /// Writes until the dictation ends. `close_microphone` makes the last words final.
    fn follow(
        mut self,
        signals: &Receiver<Signal>,
        close_microphone: impl Fn(),
    ) -> Result<(), Problem> {
        loop {
            let signal = match signals.recv_timeout(TICK) {
                Ok(signal) => Some(signal),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            let now = Instant::now();
            let mut finish = false;
            match signal {
                None | Some(Signal::Typing(TypingEvent::FocusChanged)) => {}
                Some(Signal::Stop | Signal::Typing(TypingEvent::Escape)) => finish = true,
                Some(Signal::Abort | Signal::Typing(TypingEvent::Lost)) => return Ok(()),
                Some(Signal::Heard(SessionMessage::Recognition(event))) => match event {
                    DictationEvent::Text { committed, pending } => {
                        if !(committed.is_empty() && pending.is_empty()) {
                            self.course.recognize(now);
                        }
                        self.phrasing.receive(committed, pending);
                    }
                    DictationEvent::Finished => {
                        self.write();
                        return Ok(());
                    }
                    DictationEvent::Failed { message } => {
                        eprintln!("[dictation] recognizing for another app: {message}");
                        return Err(Problem::Failed);
                    }
                    DictationEvent::Ready { .. } | DictationEvent::Progress { .. } => {}
                },
                Some(Signal::Heard(SessionMessage::Session(event))) => match event {
                    SessionEvent::Level { level } => self.course.hear(level, now),
                    SessionEvent::MicrophoneLost => return Err(Problem::MicrophoneLost),
                    SessionEvent::Replaced => return Ok(()),
                },
            }
            self.write();
            match self.course.step(self.text.focus().place, now) {
                Step::Wait => {}
                Step::Finish => finish = true,
                Step::End(None) => return Ok(()),
                Step::End(Some(problem)) => return Err(problem),
            }
            if finish && self.course.finish(now) {
                close_microphone();
            }
            self.show_status(now);
        }
    }

    /// Brings the text under the caret up to date. Words wait while no text has the focus.
    fn write(&mut self) {
        let focus = self.text.focus();
        if focus.place != Place::Text {
            return;
        }
        let language = self.choices.language;
        let Some(passage) = self
            .phrasing
            .next(focus.visit, focus.before.as_deref(), language)
        else {
            return;
        };
        // After a move, the words go to the next text.
        if self
            .text
            .write(focus.visit, &passage.commit, &passage.pending)
            .is_ok()
        {
            self.phrasing.written(passage);
        }
    }

    fn show_status(&mut self, now: Instant) {
        let focus = self.text.focus();
        if focus.place != Place::Text {
            self.status = None;
            return;
        }
        let texts = &self.choices.texts;
        let status = if self.course.finishing() {
            ""
        } else if self.course.silent(now) {
            &texts.no_sound
        } else {
            &texts.listening
        };
        // The desktop hides the status when the focus changes.
        if self
            .status
            .as_ref()
            .is_none_or(|(visit, shown)| *visit != focus.visit || shown != status)
        {
            self.text.show_status(status);
            self.status = Some((focus.visit, status.to_owned()));
        }
    }
}
