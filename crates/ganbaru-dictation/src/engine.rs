//! The recognizer itself: loading the models, finding out the language, and turning audio into
//! words.

mod ear;
mod live;

use std::path::PathBuf;
use std::sync::Arc;

use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription, lid};

use crate::language::{Language, SpeechModel};
use crate::protocol::Input;
use crate::{
    DETECTION_MODEL_FILE, DictationEvent, Mode, SAMPLE_RATE, Settings, VOICE_MODEL_FILE, Word,
};
use ear::Detector;

/// Reads one included model file by its name.
pub type ReadModel = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

/// Where the files that come with the app are.
#[derive(Clone)]
pub enum IncludedModels {
    Folder(PathBuf),
    /// Inside the app package, which only the function can read.
    Package(ReadModel),
}

/// Where the model files are.
#[derive(Clone)]
pub struct ModelFiles {
    pub included: IncludedModels,
    /// Folder of the models that the app downloaded.
    pub downloads: Option<PathBuf>,
}

impl ModelFiles {
    fn read(&self, file: &str) -> Result<Vec<u8>, String> {
        match &self.included {
            IncludedModels::Folder(folder) => {
                std::fs::read(folder.join(file)).map_err(|error| unloaded(file, error))
            }
            IncludedModels::Package(read) => read(file),
        }
    }

    fn load(&self, model: &SpeechModel) -> Result<Models, String> {
        let downloaded = if model.is_included() {
            None
        } else {
            let folder = self.downloads.as_ref();
            Some(folder.ok_or_else(|| unloaded(model.name, "no folder of downloads"))?)
        };
        match &self.included {
            // Read one tensor at a time, so the file is never in memory beside the model.
            IncludedModels::Folder(included) => Models::load_file(
                downloaded.unwrap_or(included).join(model.file()),
                included.join(VOICE_MODEL_FILE),
            ),
            IncludedModels::Package(read) => {
                let recognition = match downloaded {
                    Some(folder) => std::fs::read(folder.join(model.file()))
                        .map_err(|error| unloaded(model.name, error))?,
                    None => read(&model.file())?,
                };
                Models::load(Files {
                    asr: &recognition,
                    vad: &read(VOICE_MODEL_FILE)?,
                })
            }
        }
        .map_err(|error| unloaded(model.name, error))
    }

    fn load_detector(&self) -> Result<lid::Model, String> {
        let mut detector = lid::Model::from_bytes(&self.read(DETECTION_MODEL_FILE)?)
            .map_err(|error| unloaded(DETECTION_MODEL_FILE, error))?;
        detector
            .set_vad(&self.read(VOICE_MODEL_FILE)?)
            .map_err(|error| unloaded(VOICE_MODEL_FILE, error))?;
        Ok(detector)
    }
}

fn unloaded(what: &str, error: impl std::fmt::Display) -> String {
    format!("load the speech models: {what}: {error}")
}

/// The speech model in memory. One is loaded at a time.
struct Library {
    files: ModelFiles,
    threads: usize,
    loaded: Option<(&'static SpeechModel, Models)>,
}

impl Library {
    /// The model that hears `language`.
    fn hearing(&mut self, language: Language) -> Result<&Models, String> {
        let model = language.model();
        let current = self.loaded.take().filter(|(loaded, _)| *loaded == model);
        let current = match current {
            Some(current) => current,
            None => {
                let mut models = self.files.load(model)?;
                models.set_threads(self.threads);
                (model, models)
            }
        };
        Ok(&self.loaded.insert(current).1)
    }
}

/// Loads the models, then recognizes the audio that `next` delivers until it finishes, and reports
/// to `emit`. `None` from `next` cancels: nothing more is recognized or reported. `confined` is
/// what [`DictationEvent::Ready`] reports.
///
/// # Errors
///
/// Fails when a model file is missing or is not a model, or when there is no language to hear.
pub fn run(
    files: ModelFiles,
    settings: &Settings,
    confined: bool,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    let preferred = *settings
        .languages
        .first()
        .ok_or("a dictation needs a language")?;
    let detector = if Detector::is_needed(&settings.languages) {
        let mut model = files.load_detector()?;
        model.set_threads(settings.threads);
        Some(Detector::new(model, settings.languages.clone()))
    } else {
        None
    };
    let mut library = Library {
        files,
        threads: settings.threads,
        loaded: None,
    };
    library.hearing(preferred)?;
    emit(DictationEvent::Ready { confined });
    match settings.mode {
        Mode::Live { low_cpu } => {
            live::hear(&mut library, detector, preferred, low_cpu, next, emit)
        }
        Mode::Recording => recording(&mut library, detector, preferred, next, emit),
    }
}

/// Speech that settles the language of a recording.
const RECORDING_SPEECH: usize = 10 * SAMPLE_RATE as usize;
/// Audio of a recording after which its language is settled with the speech it has.
const RECORDING_WAIT: usize = 60 * SAMPLE_RATE as usize;
/// New audio of a recording between two looks for speech.
const RECORDING_LOOK: usize = 10 * SAMPLE_RATE as usize;

fn recording(
    library: &mut Library,
    detector: Option<Detector>,
    mut language: Language,
    next: &mut dyn FnMut() -> Option<Input>,
    emit: &mut dyn FnMut(DictationEvent),
) -> Result<(), String> {
    let mut audio = Vec::new();
    let mut finished = false;
    if let Some(detector) = detector {
        let mut looked_at = 0;
        loop {
            match next() {
                None => return Ok(()),
                Some(Input::Audio(bytes)) => audio.extend(samples(&bytes)),
                Some(Input::Language(_)) => return Err(ONE_LANGUAGE.into()),
                Some(Input::Finish) => finished = true,
            }
            if !finished && audio.len() < looked_at + RECORDING_LOOK {
                continue;
            }
            looked_at = audio.len();
            if finished
                || audio.len() >= RECORDING_WAIT
                || detector.speech(&audio) >= RECORDING_SPEECH
            {
                break;
            }
        }
        if let Some((heard, _)) = detector.detect(&audio) {
            language = heard;
        }
        emit(DictationEvent::Language { language });
    }
    let mut transcription = Transcription::new(
        library.hearing(language)?,
        language.in_model(),
        DEFAULT_BEAM,
    )?;
    transcription.push(&audio);
    drop(audio);
    loop {
        if finished {
            transcription.finish();
        }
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
        match next() {
            None => return Ok(()),
            Some(Input::Audio(bytes)) => transcription.push(&samples(&bytes)),
            Some(Input::Language(_)) => return Err(ONE_LANGUAGE.into()),
            Some(Input::Finish) => finished = true,
        }
    }
}

const ONE_LANGUAGE: &str = "a recording is recognized in one language";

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

    #[test]
    fn audio_bytes_become_samples_between_minus_one_and_one() {
        let bytes: Vec<u8> = [0_i16, i16::MIN, 16_384]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        assert_eq!(samples(&bytes), [0.0, -1.0, 0.5]);
    }
}
