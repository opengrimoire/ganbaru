//! Finding out which of the wanted languages a person speaks.

use tinyasr::lid;

use super::seconds;
use crate::SAMPLE_RATE;
use crate::language::Language;

const fn milliseconds(count: usize) -> usize {
    SAMPLE_RATE as usize / 1_000 * count
}

/// Speech that can settle the language, when the detector is sure.
const ENOUGH: usize = milliseconds(1_200);
/// How sure the detector has to be, from 0 to 1. Similar languages such as Spanish and Italian
/// often need more speech than `ENOUGH`.
const SURE: f32 = 0.7;
/// Speech that settles the language even when the detector is not sure.
const PLENTY: usize = milliseconds(4_200);
/// Silence after a short phrase that gives it a language, before enough speech settles it.
const PAUSE: usize = milliseconds(500);
/// New audio between two looks for speech.
const LOOK_EVERY: usize = milliseconds(300);
/// Silence kept before speech begins, so a soft first sound is not lost.
const LEAD_IN: usize = milliseconds(500);
/// Most audio kept without a final word.
const LONGEST: usize = milliseconds(30_000);

/// The audio since the last final word. It can be heard again in another language.
#[derive(Default)]
pub(super) struct Track {
    /// Samples of the dictation before `audio`.
    start: usize,
    audio: Vec<f32>,
}

impl Track {
    pub(super) fn push(&mut self, samples: &[f32]) {
        self.audio.extend_from_slice(samples);
        self.keep(LONGEST);
    }

    pub(super) fn audio(&self) -> &[f32] {
        &self.audio
    }

    /// Seconds of the dictation before this audio.
    pub(super) fn starts_at(&self) -> f32 {
        seconds(self.start)
    }

    /// Forgets the audio before this second of the dictation.
    pub(super) fn drop_until(&mut self, second: f32) {
        let sample = (second * SAMPLE_RATE as f32) as usize;
        self.drop_first(sample.saturating_sub(self.start));
    }

    fn end(&self) -> usize {
        self.start + self.audio.len()
    }

    fn keep(&mut self, samples: usize) {
        self.drop_first(self.audio.len().saturating_sub(samples));
    }

    fn drop_first(&mut self, count: usize) {
        let count = count.min(self.audio.len());
        self.audio.drain(..count);
        self.start += count;
    }
}

/// The language model that tells the wanted languages apart.
pub(super) struct Detector {
    model: lid::Model,
    /// The wanted languages, the preferred one first.
    languages: Vec<Language>,
}

impl Detector {
    /// Whether the languages can be told apart at all. Two scripts of one language cannot.
    pub(super) fn is_needed(languages: &[Language]) -> bool {
        languages
            .iter()
            .any(|language| language.in_detector() != languages[0].in_detector())
    }

    pub(super) fn new(model: lid::Model, languages: Vec<Language>) -> Self {
        Self { model, languages }
    }

    /// The language that is spoken and how sure that is, or `None` when nobody speaks. Of two
    /// scripts of one language it is the first that is wanted.
    pub(super) fn detect(&self, audio: &[f32]) -> Option<(Language, f32)> {
        let codes: Vec<&str> = self
            .languages
            .iter()
            .map(|language| language.in_detector())
            .collect();
        let (heard, sure) = self.model.detect(audio, &codes)?;
        self.languages
            .iter()
            .copied()
            .find(|language| language.in_detector() == heard)
            .map(|language| (language, sure))
    }

    /// Samples of speech in the audio.
    pub(super) fn speech(&self, audio: &[f32]) -> usize {
        total(&self.speech_ranges(audio))
    }

    fn speech_ranges(&self, audio: &[f32]) -> Vec<(usize, usize)> {
        self.model.speech_ranges(audio).unwrap_or_default()
    }
}

fn total(ranges: &[(usize, usize)]) -> usize {
    ranges.iter().map(|(start, end)| end - start).sum()
}

/// Whether this much speech settles the language of the dictation.
fn settles(speech: usize, sure: f32) -> bool {
    speech >= PLENTY || speech >= ENOUGH && sure >= SURE
}

/// Whether a phrase that has no language yet is over. `ranges` is where `length` samples of audio
/// have speech, `checked` the sample until which the speech already got a language, and `last` says
/// that no audio follows.
fn phrase_is_over(ranges: &[(usize, usize)], length: usize, checked: usize, last: bool) -> bool {
    ranges
        .last()
        .is_some_and(|&(_, end)| end > checked && (last || length - end >= PAUSE))
}

/// Listens for the language of a live dictation until it is settled.
pub(super) struct Ear {
    detector: Option<Detector>,
    /// Sample of the dictation at the last look for speech.
    looked_at: usize,
    /// Sample of the dictation until which speech got a language.
    checked: usize,
    /// Second of the dictation until which the language is known.
    known_until: f32,
}

impl Ear {
    /// Without a detector the language is known from the start.
    pub(super) fn new(detector: Option<Detector>) -> Self {
        let known_until = if detector.is_some() {
            0.0
        } else {
            f32::INFINITY
        };
        Self {
            detector,
            looked_at: 0,
            checked: 0,
            known_until,
        }
    }

    /// Second of the dictation until which the language is known.
    pub(super) fn known_until(&self) -> f32 {
        self.known_until
    }

    /// Stops listening: the language is known for the rest of the dictation.
    pub(super) fn settle(&mut self) {
        self.detector = None;
        self.known_until = f32::INFINITY;
    }

    /// The language spoken in `track`, once its speech is enough to tell. `last` says that no
    /// audio follows.
    pub(super) fn listen(&mut self, track: &mut Track, last: bool) -> Option<Language> {
        let detector = self.detector.as_ref()?;
        if !last && track.end() < self.looked_at + LOOK_EVERY {
            return None;
        }
        self.looked_at = track.end();
        let ranges = detector.speech_ranges(track.audio());
        let Some(&(_, speech_end)) = ranges.last() else {
            track.keep(LEAD_IN);
            return None;
        };
        let speech = total(&ranges);
        let phrase_is_over = phrase_is_over(
            &ranges,
            track.audio().len(),
            self.checked.saturating_sub(track.start),
            last,
        );
        if speech < ENOUGH && !phrase_is_over {
            return None;
        }
        let (heard, sure) = detector.detect(track.audio())?;
        if settles(speech, sure) {
            self.settle();
        } else if phrase_is_over {
            // A later phrase can still get another language.
            self.checked = track.start + speech_end;
            self.known_until = seconds(track.end());
        } else {
            return None;
        }
        Some(heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enough_speech_settles_the_language_when_the_detector_is_sure() {
        assert!(!settles(ENOUGH - 1, 1.0));
        assert!(!settles(ENOUGH, SURE - 0.1));
        assert!(settles(ENOUGH, SURE));
        assert!(!settles(PLENTY - 1, 0.0));
        assert!(settles(PLENTY, 0.0));
    }

    #[test]
    fn a_phrase_is_over_once_after_a_pause_or_at_the_end() {
        let second = SAMPLE_RATE as usize;
        let phrase = [(0, second / 2)];
        assert!(!phrase_is_over(&[], second, 0, true));
        assert!(!phrase_is_over(&phrase, second / 2, 0, false));
        assert!(phrase_is_over(&phrase, second / 2, 0, true));
        assert!(phrase_is_over(&phrase, second, 0, false));
        assert!(!phrase_is_over(&phrase, 3 * second, second / 2, false));
    }

    #[test]
    fn a_track_keeps_its_place_in_the_dictation() {
        let mut track = Track::default();
        track.push(&vec![0.0; 4 * SAMPLE_RATE as usize]);
        track.drop_until(1.5);
        assert_eq!(track.starts_at(), 1.5);
        assert_eq!(track.audio().len(), SAMPLE_RATE as usize * 5 / 2);
        // Audio that is already gone stays gone.
        track.drop_until(1.0);
        assert_eq!(track.starts_at(), 1.5);
        track.push(&vec![0.0; LONGEST]);
        assert_eq!(track.audio().len(), LONGEST);
        assert_eq!(track.starts_at(), 4.0);
    }

    #[test]
    fn only_languages_that_sound_different_need_detection() {
        let languages = |codes: &[&str]| -> Vec<Language> {
            codes
                .iter()
                .map(|code| Language::from_code(code).expect("is listed"))
                .collect()
        };
        assert!(Detector::is_needed(&languages(&["en", "es"])));
        assert!(!Detector::is_needed(&languages(&["fr"])));
        assert!(!Detector::is_needed(&languages(&["sr-Cyrl", "sr-Latn"])));
    }
}
