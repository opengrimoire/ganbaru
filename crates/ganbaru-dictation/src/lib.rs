//! Offline speech to text for dictation and for recordings.
//!
//! The recognizer is TinyASR with one bundled model for English, Spanish, Italian, and Portuguese.
//! It hears 16 kHz mono audio and reports words while the user speaks: pending words can still
//! change, and committed words are final. No audio and no text leaves the device.
//!
//! On desktop the recognizer runs in the `ganbaru-dictation` helper process, one for each
//! dictation, so the app keeps no recognition memory between dictations and a fault in the
//! recognizer cannot take the app down. On Linux the helper confines itself before it hears any
//! audio. Android cannot ship a second program, so there the recognizer runs on a thread.

mod dictation;
#[cfg(feature = "engine")]
pub mod engine;
mod locate;
mod phrasing;
pub mod protocol;
mod sessions;

#[cfg(feature = "engine")]
pub use dictation::ModelBytes;
pub use dictation::{Dictation, DictationError, EventSink, Recognizer};
pub use phrasing::{Passage, Phrasing};
pub use sessions::{Dictations, Listener};

use serde::{Deserialize, Serialize};

/// Samples per second of the audio the recognizer hears.
pub const SAMPLE_RATE: u32 = 16_000;
/// Bytes of one second of signed 16-bit mono audio.
pub const BYTES_PER_SECOND: usize = SAMPLE_RATE as usize * 2;
/// File name of the recognition model.
pub const RECOGNITION_MODEL_FILE: &str = "en-es-it-pt.tzf";
/// File name of the voice activity model.
pub const VOICE_MODEL_FILE: &str = "silero_vad.onnx";

/// A language the bundled model recognizes. One dictation hears one language at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Es,
    It,
    Pt,
}

impl Language {
    /// Every language of the bundled model.
    pub const ALL: [Self; 4] = [Self::En, Self::Es, Self::It, Self::Pt];

    /// The code the model names the language with.
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
            Self::It => "it",
            Self::Pt => "pt",
        }
    }

    /// The language with this code.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.code() == code)
    }
}

/// What the recognizer hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A person speaking now: words appear while they speak.
    Live {
        /// Decodes less often, for slower processors.
        low_cpu: bool,
    },
    /// Stored audio, recognized as fast as it arrives.
    Recording,
}

/// How one dictation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub language: Language,
    pub mode: Mode,
    /// Threads the recognizer computes on.
    pub threads: usize,
}

impl Settings {
    /// Live dictation settings for this device.
    pub fn live(language: Language) -> Self {
        let processors = processors();
        Self {
            language,
            mode: Mode::Live {
                low_cpu: cfg!(target_os = "android") || processors <= LOW_CPU_PROCESSORS,
            },
            threads: threads_for(processors),
        }
    }

    /// Settings that recognize a recording on this device.
    pub fn recording(language: Language) -> Self {
        Self {
            language,
            mode: Mode::Recording,
            threads: threads_for(processors()),
        }
    }
}

/// Devices with this many processors or fewer decode less often.
const LOW_CPU_PROCESSORS: usize = 4;
/// More threads than this do not make live recognition measurably faster.
const MAX_THREADS: usize = 2;

fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

fn threads_for(processors: usize) -> usize {
    (processors / 2).clamp(1, MAX_THREADS)
}

/// A recognized word with its punctuation, and when it was said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    /// Whether the word follows the one before it without a space.
    pub join: bool,
    /// Seconds from the start of the audio.
    pub start: f32,
    pub end: f32,
}

/// What a dictation reports, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DictationEvent {
    /// The models are loaded. Audio sent before this is recognized too.
    Ready {
        /// Whether the kernel keeps the helper from files and the network.
        confined: bool,
    },
    /// New final words, and the words after them that can still change. `pending` replaces the
    /// pending words of the previous event.
    Text {
        committed: Vec<Word>,
        pending: Vec<Word>,
    },
    /// Seconds of a recording that are recognized.
    Progress { seconds: f32 },
    /// All audio is recognized and every word is final. Nothing follows.
    Finished,
    /// Recognition stopped. Nothing follows.
    Failed { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_found_by_its_code() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::from_code("fr"), None);
    }

    #[test]
    fn the_recognizer_leaves_processors_for_the_rest_of_the_device() {
        assert_eq!(threads_for(1), 1);
        assert_eq!(threads_for(2), 1);
        assert_eq!(threads_for(4), 2);
        assert_eq!(threads_for(16), 2);
    }

    #[test]
    fn events_keep_their_wire_shape() {
        let event = DictationEvent::Text {
            committed: Vec::new(),
            pending: vec![Word {
                text: "Hola".into(),
                join: false,
                start: 0.5,
                end: 1.0,
            }],
        };
        assert_eq!(
            serde_json::to_value(&event).expect("serializes"),
            serde_json::json!({
                "kind": "text",
                "committed": [],
                "pending": [{ "text": "Hola", "join": false, "start": 0.5, "end": 1.0 }],
            })
        );
    }
}
