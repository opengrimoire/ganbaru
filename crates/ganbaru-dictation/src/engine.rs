//! The recognizer itself: loading the models and turning audio into words.

use std::path::Path;

use tinyasr::{DEFAULT_BEAM, Event, Files, Models, Options, Session, Transcription};

use crate::protocol::Input;
use crate::{
    DictationEvent, Language, Mode, RECOGNITION_MODEL_FILE, SAMPLE_RATE, Settings,
    VOICE_MODEL_FILE, Word,
};

/// Loads both models from `folder`. The recognition model is read one tensor at a time.
///
/// # Errors
///
/// Fails when a file is missing or is not a model.
pub fn load_folder(folder: &Path) -> Result<Models, String> {
    Models::load_file(
        folder.join(RECOGNITION_MODEL_FILE),
        folder.join(VOICE_MODEL_FILE),
    )
    .map_err(|error| format!("load the speech models: {error}"))
}

/// Loads both models from memory.
///
/// # Errors
///
/// Fails when the bytes are not models.
pub fn load_bytes(recognition: &[u8], voice: &[u8]) -> Result<Models, String> {
    Models::load(Files {
        asr: recognition,
        vad: voice,
    })
    .map_err(|error| format!("load the speech models: {error}"))
}

/// Recognizes the audio that `next` delivers until it finishes, and reports to `emit`. `None` from
/// `next` cancels: nothing more is recognized or reported.
///
/// # Errors
///
/// Fails when the models do not have a requested language.
pub fn run(
    models: &mut Models,
    settings: Settings,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    models.set_threads(settings.threads);
    match settings.mode {
        Mode::Live { low_cpu } => live(models, settings.language, low_cpu, next, emit),
        Mode::Recording => recording(models, settings.language, next, emit),
    }
}

fn live(
    models: &Models,
    mut language: Language,
    low_cpu: bool,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    let mut heard_samples = 0_usize;
    // Each pass of this loop hears one language.
    loop {
        let options = Options {
            low_cpu,
            ..Options::default()
        };
        let mut session = Session::new(models, language.code(), options)?;
        let mut text = LiveText::starting_at(seconds(heard_samples));
        loop {
            match next() {
                None => return Ok(()),
                Some(Input::Audio(audio)) => {
                    let samples = samples(&audio);
                    heard_samples += samples.len();
                    if let Some(event) = text.apply(session.push(&samples)) {
                        emit(event);
                    }
                }
                Some(Input::Language(other)) if other == language => {}
                Some(Input::Language(other)) => {
                    emit(text.finish(session.finish()));
                    language = other;
                    break;
                }
                Some(Input::Finish) => {
                    emit(text.finish(session.finish()));
                    emit(DictationEvent::Finished);
                    return Ok(());
                }
            }
        }
    }
}

fn recording(
    models: &Models,
    language: Language,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    let mut transcription = Transcription::new(models, language.code(), DEFAULT_BEAM)?;
    loop {
        let finished = match next() {
            None => return Ok(()),
            Some(Input::Audio(audio)) => {
                transcription.push(&samples(&audio));
                false
            }
            Some(Input::Language(_)) => {
                return Err("a recording is recognized in one language".into());
            }
            Some(Input::Finish) => {
                transcription.finish();
                true
            }
        };
        while let Some(words) = transcription.next() {
            emit(DictationEvent::Text {
                committed: words.into_iter().map(|word| shifted(word, 0.0)).collect(),
                pending: Vec::new(),
            });
            emit(DictationEvent::Progress {
                seconds: transcription.position(),
            });
        }
        if finished {
            emit(DictationEvent::Finished);
            return Ok(());
        }
    }
}

/// The words of one live session, timed from the start of the whole dictation.
struct LiveText {
    start: f32,
    pending: Vec<Word>,
}

impl LiveText {
    fn starting_at(start: f32) -> Self {
        Self {
            start,
            pending: Vec::new(),
        }
    }

    /// The change that `events` make, or `None` when they change nothing.
    fn apply(&mut self, events: Vec<Event>) -> Option<DictationEvent> {
        let mut committed = Vec::new();
        let mut changed = false;
        for event in events {
            match event {
                Event::Commit(words) => {
                    changed = true;
                    committed.extend(words.into_iter().map(|word| shifted(word, self.start)));
                }
                Event::Partial { open, tail } => {
                    changed = true;
                    self.pending = open
                        .into_iter()
                        .chain(tail)
                        .map(|word| shifted(word, self.start))
                        .collect();
                }
                // Replace exists only with a paragraph model, and Eou is diagnostics.
                Event::Replace(_) | Event::Eou { .. } => {}
            }
        }
        changed.then(|| DictationEvent::Text {
            committed,
            pending: self.pending.clone(),
        })
    }

    /// The last change of a finished session, which leaves nothing pending.
    fn finish(mut self, events: Vec<Event>) -> DictationEvent {
        let committed = match self.apply(events) {
            Some(DictationEvent::Text { committed, .. }) => committed,
            _ => Vec::new(),
        };
        DictationEvent::Text {
            committed,
            pending: Vec::new(),
        }
    }
}

fn shifted(word: tinyasr::Word, by: f32) -> Word {
    Word {
        text: word.text,
        join: word.join,
        start: word.start + by,
        end: word.end + by,
    }
}

fn seconds(samples: usize) -> f32 {
    samples as f32 / SAMPLE_RATE as f32
}

fn samples(audio: &[u8]) -> Vec<f32> {
    audio
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
        .collect()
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

    fn texts(words: &[Word]) -> Vec<&str> {
        words.iter().map(|word| word.text.as_str()).collect()
    }

    #[test]
    fn pending_words_are_replaced_and_kept_until_the_next_change() {
        let mut text = LiveText::starting_at(0.0);
        text.apply(vec![Event::Partial {
            open: vec![word("Hola", 0.0)],
            tail: vec![word("mudo", 0.5)],
        }]);
        let Some(DictationEvent::Text { committed, pending }) = text.apply(vec![Event::Partial {
            open: vec![word("Hola", 0.0), word("mundo", 0.5)],
            tail: Vec::new(),
        }]) else {
            panic!("the partial changes the text");
        };
        assert!(committed.is_empty());
        assert_eq!(texts(&pending), ["Hola", "mundo"]);
        assert_eq!(text.apply(vec![Event::Eou { at: 1.0, p: 0.9 }]), None);
    }

    #[test]
    fn a_later_session_continues_the_times_and_finishes_with_nothing_pending() {
        let mut text = LiveText::starting_at(10.0);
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

    #[test]
    fn audio_bytes_become_samples_between_minus_one_and_one() {
        let bytes: Vec<u8> = [0_i16, i16::MIN, 16_384]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        assert_eq!(samples(&bytes), [0.0, -1.0, 0.5]);
    }
}
