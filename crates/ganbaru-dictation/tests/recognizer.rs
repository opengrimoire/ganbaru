//! The real helper process, with and without the speech models.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use ganbaru_dictation::{
    BYTES_PER_SECOND, Dictation, DictationEvent, Language, Recognizer, Settings,
};

const PATIENCE: Duration = Duration::from_secs(120);
/// Bytes before the samples of a plain WAV file.
const WAV_HEADER_BYTES: usize = 44;

fn start(models: PathBuf, settings: Settings) -> (Dictation, mpsc::Receiver<DictationEvent>) {
    let (sender, events) = mpsc::channel();
    let dictation = Dictation::start(
        Recognizer::Helper {
            program: env!("CARGO_BIN_EXE_ganbaru-dictation").into(),
            models,
            downloads: None,
        },
        settings,
        Box::new(move |event| {
            let _ = sender.send(event);
        }),
    )
    .expect("the helper starts");
    (dictation, events)
}

#[test]
fn a_helper_without_models_says_so() {
    let (_dictation, events) = start(
        "/nonexistent".into(),
        Settings::live(vec![Language::ENGLISH]),
    );
    assert!(matches!(
        events.recv_timeout(PATIENCE),
        Ok(DictationEvent::Failed { message }) if message.contains("speech models")
    ));
}

/// Recognizes `GANBARU_DICTATION_SAMPLE`, a plain 16 kHz mono WAV file of Spanish speech, as live
/// speech and as a recording, and prints both texts. English is the preferred language, so the
/// recognizer has to find out that it hears Spanish.
#[test]
#[ignore = "needs the downloaded speech models and a speech sample"]
fn the_helper_recognizes_a_sample() {
    let sample = std::env::var_os("GANBARU_DICTATION_SAMPLE").expect("names a sample");
    let audio = std::fs::read(sample).expect("reads the sample");
    let audio = &audio[WAV_HEADER_BYTES..];
    let spanish = Language::from_code("es").expect("is listed");
    for settings in [
        Settings::live(vec![Language::ENGLISH, spanish]),
        Settings::recording(vec![Language::ENGLISH, spanish]),
    ] {
        let mode = settings.mode;
        let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("models");
        let (dictation, events) = start(models, settings);
        for second in audio.chunks(BYTES_PER_SECOND) {
            dictation.push(second).expect("takes audio");
        }
        dictation.finish().expect("finishes");
        let mut text = Vec::new();
        let mut heard = None;
        loop {
            match events.recv_timeout(PATIENCE).expect("reports an end") {
                DictationEvent::Ready { confined } => println!("confined: {confined}"),
                DictationEvent::Text { committed, .. } => {
                    text.extend(committed.into_iter().map(|word| word.text));
                }
                DictationEvent::Language { language } => heard = Some(language),
                DictationEvent::Progress { .. } => {}
                DictationEvent::Finished => break,
                DictationEvent::Failed { message } => panic!("{message}"),
            }
        }
        println!("{mode:?}: {}", text.join(" "));
        assert_eq!(heard, Some(spanish));
        assert!(text.len() > 3, "a sample of speech has words");
    }
}
