//! Live dictation: words appear while a person speaks.
//!
//! The recognizer starts in the preferred language at once. Its words stay pending until the
//! language is known. When the person speaks another language, the audio since the last final word
//! is heard again in that one.

use tinyasr::{Event, Options, Session};

use super::ear::{Detector, Ear, Track};
use super::{Library, samples, shifted};
use crate::language::Language;
use crate::protocol::Input;
use crate::{DictationEvent, Word};

pub(super) fn hear(
    library: &mut Library,
    detector: Option<Detector>,
    mut language: Language,
    low_cpu: bool,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    let mut ear = Ear::new(detector);
    let mut track = Track::default();
    let mut reported = None;
    let mut finished = false;
    // Each pass of this loop hears one language.
    loop {
        let options = Options {
            low_cpu,
            ..Options::default()
        };
        let mut session = Session::new(library.hearing(language)?, language.in_model(), options)?;
        let mut text = LiveText::new(track.starts_at(), ear.known_until());
        if !track.audio().is_empty() {
            let events = session.push(track.audio());
            // Replaces the pending words of the other language, even with none.
            let change = text.apply(events).unwrap_or_else(|| text.change());
            deliver(change, &mut track, emit);
        }
        loop {
            if finished {
                emit(text.finish(session.finish()));
                emit(DictationEvent::Finished);
                return Ok(());
            }
            let heard = match next() {
                None => return Ok(()),
                Some(Input::Audio(audio)) => {
                    let samples = samples(&audio);
                    track.push(&samples);
                    if let Some(change) = text.apply(session.push(&samples)) {
                        deliver(change, &mut track, emit);
                    }
                    ear.listen(&mut track, false)
                }
                Some(Input::Language(chosen)) => {
                    ear.settle();
                    Some(chosen)
                }
                Some(Input::Finish) => {
                    finished = true;
                    ear.listen(&mut track, true)
                }
            };
            if let Some(heard) = heard {
                if reported != Some(heard) {
                    reported = Some(heard);
                    emit(DictationEvent::Language { language: heard });
                }
                if heard != language {
                    language = heard;
                    break;
                }
            }
            if let Some(change) = text.know(ear.known_until()) {
                deliver(change, &mut track, emit);
            }
        }
    }
}

/// Reports a change and forgets the audio of its final words.
fn deliver(change: DictationEvent, track: &mut Track, emit: &mut dyn FnMut(DictationEvent)) {
    if let DictationEvent::Text { committed, .. } = &change
        && let Some(last) = committed.last()
    {
        track.drop_until(last.end);
    }
    emit(change);
}

/// The words of one live session, timed from the start of the whole dictation.
struct LiveText {
    start: f32,
    /// Second of the dictation until which the language is known.
    known_until: f32,
    /// Words that the recognizer does not change, while their language is not known.
    held: Vec<Word>,
    /// Words that the recognizer can still change.
    open: Vec<Word>,
}

impl LiveText {
    fn new(start: f32, known_until: f32) -> Self {
        Self {
            start,
            known_until,
            held: Vec::new(),
            open: Vec::new(),
        }
    }

    /// The change that `events` make, or `None` when they change nothing.
    fn apply(&mut self, events: Vec<Event>) -> Option<DictationEvent> {
        self.take(events).then(|| self.change())
    }

    /// Takes the words of `events` and returns whether they change anything.
    fn take(&mut self, events: Vec<Event>) -> bool {
        let mut changed = false;
        for event in events {
            match event {
                Event::Commit(words) => {
                    changed = true;
                    self.held
                        .extend(words.into_iter().map(|word| shifted(word, self.start)));
                }
                Event::Partial { open, tail } => {
                    changed = true;
                    self.open = open
                        .into_iter()
                        .chain(tail)
                        .map(|word| shifted(word, self.start))
                        .collect();
                }
                // Replace exists only with a paragraph model, and Eou is diagnostics.
                Event::Replace(_) | Event::Eou { .. } => {}
            }
        }
        changed
    }

    /// The change that knowing the language until this second makes.
    fn know(&mut self, until: f32) -> Option<DictationEvent> {
        self.known_until = until;
        self.is_final().then(|| self.change())
    }

    /// Whether held words can become final.
    fn is_final(&self) -> bool {
        self.held
            .last()
            .is_some_and(|last| last.end <= self.known_until)
    }

    /// The words as they are now. Held words of a known language become final.
    fn change(&mut self) -> DictationEvent {
        let committed = if self.is_final() {
            std::mem::take(&mut self.held)
        } else {
            Vec::new()
        };
        DictationEvent::Text {
            committed,
            pending: self.held.iter().chain(&self.open).cloned().collect(),
        }
    }

    /// The last change of a finished session, which leaves nothing pending.
    fn finish(mut self, events: Vec<Event>) -> DictationEvent {
        self.take(events);
        DictationEvent::Text {
            committed: self.held,
            pending: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start: f32) -> tinyasr::Word {
        tinyasr::Word {
            text: text.into(),
            start,
            end: start + 0.5,
            join: false,
        }
    }

    fn texts(change: Option<DictationEvent>) -> (Vec<String>, Vec<String>) {
        let Some(DictationEvent::Text { committed, pending }) = change else {
            panic!("the text changes");
        };
        let texts = |words: Vec<Word>| words.into_iter().map(|word| word.text).collect();
        (texts(committed), texts(pending))
    }

    #[test]
    fn pending_words_are_replaced_and_kept_until_the_next_change() {
        let mut text = LiveText::new(0.0, f32::INFINITY);
        text.apply(vec![Event::Partial {
            open: vec![word("Hola", 0.0)],
            tail: vec![word("mudo", 0.5)],
        }]);
        let (committed, pending) = texts(text.apply(vec![Event::Partial {
            open: vec![word("Hola", 0.0), word("mundo", 0.5)],
            tail: Vec::new(),
        }]));
        assert!(committed.is_empty());
        assert_eq!(pending, ["Hola", "mundo"]);
        assert_eq!(text.apply(vec![Event::Eou { at: 1.0, p: 0.9 }]), None);
    }

    #[test]
    fn words_stay_pending_until_their_language_is_known() {
        let mut text = LiveText::new(2.0, 0.0);
        let (committed, pending) = texts(text.apply(vec![
            Event::Commit(vec![word("Ola.", 0.0)]),
            Event::Partial {
                open: vec![word("Como", 1.0)],
                tail: Vec::new(),
            },
        ]));
        assert!(committed.is_empty());
        assert_eq!(pending, ["Ola.", "Como"]);
        assert_eq!(text.know(2.4), None);
        let (committed, pending) = texts(text.know(2.5));
        assert_eq!(committed, ["Ola."]);
        assert_eq!(pending, ["Como"]);
        assert_eq!(text.know(f32::INFINITY), None);
    }

    #[test]
    fn a_later_session_continues_the_times_and_finishes_with_nothing_pending() {
        let mut text = LiveText::new(10.0, 0.0);
        text.apply(vec![Event::Partial {
            open: vec![word("Good", 1.0)],
            tail: Vec::new(),
        }]);
        let DictationEvent::Text { committed, pending } =
            text.finish(vec![Event::Commit(vec![word("Good.", 1.0)])])
        else {
            panic!("a finished session reports text");
        };
        assert_eq!(committed[0].start, 11.0);
        assert!(pending.is_empty());
    }
}
