//! One dictation into the texts of other apps.

use super::AnywhereTexts;
use super::course::{Course, Problem, Step};
use super::system::Desk;
use crate::dictation::{
    DictationCommandError, DictationSessions, Report, SessionEvent, SessionMessage, begin, source,
};
use ganbaru_dictation::{DictationEvent, Language, Phrasing, Settings, SpeechModels, Word};
use ganbaru_system_typing::{Place, TypingError};
use serde::Serialize;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How often the session looks at the clock when nothing happens.
const TICK: Duration = Duration::from_millis(100);
/// How long the last words may wait for a text that cannot take them yet, such as while the user
/// still holds the keys of the shortcut.
const LAST_WORDS_LIMIT: Duration = Duration::from_secs(2);
const LAST_WORDS_RETRY: Duration = Duration::from_millis(50);

/// What reaches the thread of the session.
pub enum Signal {
    /// The user pressed the shortcut again, or Escape.
    Stop,
    /// The app exits, or the way into other apps is gone.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    Abort,
    /// Another text may have the focus. Windows does not tell, so the session looks at each tick.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    FocusChanged,
    Heard(SessionMessage),
}

/// What the microphone does while a dictation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Listening {
    Hearing,
    /// The microphone delivers silence.
    Silent,
    /// The microphone is closed, and the last words are on their way.
    Finishing,
}

/// What the user sees of a dictation beside its text.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub struct Status {
    pub listening: Listening,
    /// The words that can still change, where they do not stand in the text.
    pub pending: String,
    /// Loudness of the microphone, between 0 and 1.
    pub level: f32,
}

/// What the user chose for the session.
pub struct Choices {
    /// The languages the user can speak, the most likely one first.
    pub languages: Vec<Language>,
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
        Problem::Denied => &texts.denied,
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
    let desk = Desk::open(app, &choices.texts, sender).map_err(|error| {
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
            DictationCommandError::Denied => Problem::Denied,
            _ => Problem::Failed,
        }
    })?;
    let result = Writing {
        desk,
        language: choices
            .languages
            .first()
            .copied()
            .unwrap_or(Language::ENGLISH),
        phrasing: Phrasing::default(),
        course: Course::new(Instant::now(), Desk::ARRIVAL_LIMIT),
        pending: String::new(),
        level: 0.0,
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
    let settings = Settings::live(
        app.state::<SpeechModels>()
            .usable(choices.languages.clone()),
    );
    let (session, dictation) = begin(sessions, recognizer, settings, None, &report)?;
    match source::system_microphone(choices.input_id.as_deref(), dictation, report) {
        Ok(microphone) => {
            sessions.running.attach(session, microphone);
            Ok(session)
        }
        Err(error) => {
            sessions.running.cancel(session);
            Err(error)
        }
    }
}

struct Writing {
    desk: Desk,
    /// The language of the words that arrive.
    language: Language,
    phrasing: Phrasing,
    course: Course,
    pending: String,
    level: f32,
}

impl Writing {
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
                None | Some(Signal::FocusChanged) => {}
                Some(Signal::Stop) => finish = true,
                Some(Signal::Abort) => return Ok(()),
                Some(Signal::Heard(SessionMessage::Recognition(event))) => match event {
                    DictationEvent::Text { committed, pending } => {
                        if !(committed.is_empty() && pending.is_empty()) {
                            self.course.recognize(now);
                        }
                        if Desk::WRITES_PENDING {
                            self.phrasing.receive(committed, pending);
                        } else {
                            self.pending = joined(&pending);
                            self.phrasing.receive(committed, Vec::new());
                        }
                    }
                    DictationEvent::Language { language } => self.language = language,
                    DictationEvent::Finished => {
                        self.write_last(signals);
                        return Ok(());
                    }
                    DictationEvent::Failed { message } => {
                        eprintln!("[dictation] recognizing for another app: {message}");
                        return Err(Problem::Failed);
                    }
                    DictationEvent::Ready { .. } | DictationEvent::Progress { .. } => {}
                },
                Some(Signal::Heard(SessionMessage::Session(event))) => match event {
                    SessionEvent::Level { level } => {
                        self.level = level;
                        self.course.hear(level, now);
                    }
                    SessionEvent::MicrophoneLost => return Err(Problem::MicrophoneLost),
                    SessionEvent::Replaced => return Ok(()),
                },
            }
            self.write();
            match self.course.step(self.desk.focus().place, now) {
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
        let focus = self.desk.focus();
        if focus.place != Place::Text {
            return;
        }
        let Some(passage) = self
            .phrasing
            .next(focus.visit, focus.before.as_deref(), self.language)
        else {
            return;
        };
        // Words that the text does not take wait for the next try.
        if self
            .desk
            .write(focus.visit, &passage.commit, &passage.pending)
            .is_ok()
        {
            self.phrasing.written(passage);
        }
    }

    /// Writes the words that no recognition will change any more.
    fn write_last(&mut self, signals: &Receiver<Signal>) {
        let asked = Instant::now();
        loop {
            self.write();
            if !self.phrasing.has_waiting()
                || self.desk.focus().place != Place::Text
                || asked.elapsed() >= LAST_WORDS_LIMIT
            {
                return;
            }
            if let Ok(Signal::Abort) | Err(RecvTimeoutError::Disconnected) =
                signals.recv_timeout(LAST_WORDS_RETRY)
            {
                return;
            }
        }
    }

    fn show_status(&mut self, now: Instant) {
        if self.course.arriving() {
            return;
        }
        let listening = if self.course.finishing() {
            Listening::Finishing
        } else if self.course.silent(now) {
            Listening::Silent
        } else {
            Listening::Hearing
        };
        self.desk.show(&Status {
            listening,
            pending: self.pending.clone(),
            level: self.level,
        });
    }
}

/// `words` as one line.
fn joined(words: &[Word]) -> String {
    let mut line = String::new();
    for word in words {
        if !word.join && !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word.text);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_words_keep_their_joins() {
        let word = |text: &str, join| Word {
            text: text.into(),
            join,
            start: 0.0,
            end: 0.0,
        };
        assert_eq!(joined(&[]), "");
        assert_eq!(
            joined(&[word("好", true), word("的", true), word("well", false)]),
            "好的 well"
        );
    }
}
