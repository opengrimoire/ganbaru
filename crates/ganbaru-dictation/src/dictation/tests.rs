use super::*;
use std::sync::mpsc;
use std::time::Duration;

pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

fn collector() -> (EventSink, mpsc::Receiver<DictationEvent>) {
    let (sender, events) = mpsc::channel();
    (
        Box::new(move |event| {
            let _ = sender.send(event);
        }),
        events,
    )
}

/// A folder for one test, removed when the test ends.
#[cfg(unix)]
pub(crate) struct TestFolder(PathBuf);

#[cfg(unix)]
impl TestFolder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "ganbaru-dictation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).expect("creates a folder");
        Self(path)
    }
}

#[cfg(unix)]
impl Drop for TestFolder {
    fn drop(&mut self) {
        // A folder that stays only wastes a few bytes of the temporary folder.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A recognizer that is a shell script in the returned folder.
#[cfg(unix)]
pub(crate) fn helper_script(script: &str) -> (Recognizer, TestFolder) {
    let folder = TestFolder::new();
    let source = folder.0.join("source");
    let program = folder.0.join("helper");
    std::fs::write(&source, format!("#!/bin/sh\n{script}\n")).expect("writes the script");
    // Another process writes the program. A file that this one has open for writing can reach a
    // child that another test starts, and then the system refuses to run it.
    let installed = Command::new("install")
        .args(["-m", "755"])
        .args([&source, &program])
        .status()
        .expect("runs install");
    assert!(installed.success(), "installs the script");
    let recognizer = Recognizer::Helper {
        program,
        models: folder.0.clone(),
        downloads: None,
    };
    (recognizer, folder)
}

/// A dictation whose recognizer is a shell script, with the queue and events of the real one.
#[cfg(unix)]
fn scripted(script: &str) -> (Dictation, mpsc::Receiver<DictationEvent>, TestFolder) {
    let (recognizer, folder) = helper_script(script);
    let (sink, events) = collector();
    let dictation = Dictation::start(recognizer, Settings::live(vec![Language::ENGLISH]), sink)
        .expect("starts");
    (dictation, events, folder)
}

#[cfg(unix)]
#[test]
fn audio_reaches_the_helper_in_whole_blocks_and_the_rest_before_the_finish() {
    // Two blocks and a rest: three audio frames of 5 header bytes, and a finish frame.
    let audio = vec![0_u8; BLOCK_BYTES * 2 + 100];
    let expected = audio.len() + 4 * 5;
    let (dictation, events, _folder) = scripted(
        r#"bytes=$(/usr/bin/wc -c); echo "{\"kind\":\"progress\",\"seconds\":$((bytes))}"; echo '{"kind":"finished"}'"#,
    );
    for piece in audio.chunks(700) {
        dictation.push(piece).expect("sends");
    }
    dictation.finish().expect("finishes");
    assert_eq!(
        events.recv_timeout(PATIENCE),
        Ok(DictationEvent::Progress {
            seconds: expected as f32
        })
    );
    assert_eq!(events.recv_timeout(PATIENCE), Ok(DictationEvent::Finished));
}

#[cfg(unix)]
#[test]
fn a_helper_that_stops_early_or_sends_nonsense_fails_the_dictation() {
    for script in ["exit 1", "echo nonsense; /bin/sleep 60"] {
        let (_dictation, events, _folder) = scripted(script);
        assert!(matches!(
            events.recv_timeout(PATIENCE),
            Ok(DictationEvent::Failed { .. })
        ));
    }
}

#[cfg(unix)]
#[test]
fn a_cancelled_dictation_reports_nothing_and_takes_no_audio() {
    let (dictation, events, _folder) = scripted("exec /bin/sleep 60");
    dictation.cancel();
    assert_eq!(
        events.recv_timeout(PATIENCE),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(
        dictation.push(&[0; BLOCK_BYTES]),
        Err(DictationError::Ended)
    );
}

#[test]
fn a_missing_helper_does_not_start() {
    let (sink, _events) = collector();
    let result = Dictation::start(
        Recognizer::Helper {
            program: "/nonexistent/ganbaru-dictation".into(),
            models: "/nonexistent".into(),
            downloads: None,
        },
        Settings::live(vec![Language::ENGLISH]),
        sink,
    );
    assert!(matches!(result, Err(DictationError::Failed(_))));
}

#[cfg(feature = "engine")]
#[test]
fn a_recognizer_without_models_fails_the_dictation() {
    let (sink, events) = collector();
    let _dictation = Dictation::start(
        Recognizer::InProcess(crate::engine::ModelFiles {
            included: crate::engine::IncludedModels::Package(Arc::new(|_| Err("no models".into()))),
            downloads: None,
        }),
        Settings::live(vec![Language::ENGLISH]),
        sink,
    )
    .expect("starts");
    assert_eq!(
        events.recv_timeout(PATIENCE),
        Ok(DictationEvent::Failed {
            message: "no models".into()
        })
    );
}
