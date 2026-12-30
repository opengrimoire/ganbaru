//! Raw audio for speech recognition: 16 kHz mono samples from a microphone while a person speaks,
//! or from a stored recording as fast as it decodes.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::monitor::{Monitor, watch_bus};
use crate::pipeline::{
    EventSink, discard, each_buffer, element, failed, init, microphone, mono_filter,
};
use crate::{CaptureError, SPEECH_SAMPLE_RATE, VoiceInput};

/// Receives signed 16-bit little-endian mono audio on a streaming thread. It may wait, which holds
/// the decoding of a recording back. Returning `false` means it takes no more audio.
pub type AudioSink = Box<dyn FnMut(&[u8]) -> bool + Send>;

/// A microphone that delivers audio for speech recognition. Dropping it releases the microphone.
pub struct SpeechCapture {
    pipeline: gst::Pipeline,
    monitor: Arc<Monitor>,
    watcher: Option<JoinHandle<()>>,
    input: Option<VoiceInput>,
}

impl SpeechCapture {
    /// Delivers the audio of `requested`, or of the default microphone when it is gone or not
    /// given, to `audio`, and its loudness to `events`. Blocks while GStreamer changes state.
    ///
    /// # Errors
    ///
    /// Fails when GStreamer or a microphone is missing, or when the pipeline does not start.
    pub fn start(
        requested: Option<&str>,
        audio: AudioSink,
        events: EventSink,
    ) -> Result<Self, CaptureError> {
        let (source, input) = microphone(requested)?;
        Self::start_with_source(source, Some(input), audio, events)
    }

    /// Delivers the audio of a source element, which tests replace with a generated signal.
    pub fn start_with_source(
        source: gst::Element,
        input: Option<VoiceInput>,
        mut audio: AudioSink,
        events: EventSink,
    ) -> Result<Self, CaptureError> {
        init()?;
        let pipeline = gst::Pipeline::new();
        let converter = Converter::add_to(&pipeline)?;
        pipeline.add(&source).map_err(failed)?;
        source.link(&converter.first).map_err(failed)?;

        let monitor = Arc::new(Monitor::new(events));
        let level = Arc::clone(&monitor);
        let mut delivered = 0_u64;
        converter.on_audio(move |buffer| {
            level.measure(buffer);
            if let Ok(map) = buffer.map_readable() {
                delivered += map.len() as u64;
                level.set_bytes(delivered);
                // The owner stops the microphone when recognition ended.
                audio(map.as_slice());
            }
        })?;
        let (_, watcher) = watch_bus(&pipeline, Arc::clone(&monitor))?;
        let capture = Self {
            pipeline,
            monitor,
            watcher: Some(watcher),
            input,
        };
        capture
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| failed("the microphone did not start"))?;
        Ok(capture)
    }

    /// The microphone this capture hears, when it hears one.
    pub fn input(&self) -> Option<&VoiceInput> {
        self.input.as_ref()
    }
}

impl Drop for SpeechCapture {
    fn drop(&mut self) {
        self.monitor.stop();
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// Decodes the audio file at `path` for speech recognition and returns after `audio` took all of
/// it, or as soon as it takes no more.
///
/// # Errors
///
/// Fails when GStreamer is missing or cannot decode the file.
pub fn decode_speech(path: &Path, mut audio: AudioSink) -> Result<(), CaptureError> {
    init()?;
    let location = path
        .to_str()
        .ok_or_else(|| failed("the recording path is not valid text"))?;
    let source = element("filesrc")?;
    source.set_property("location", location);
    let decoder = element("decodebin")?;
    let pipeline = gst::Pipeline::new();
    let converter = Converter::add_to(&pipeline)?;
    pipeline.add_many([&source, &decoder]).map_err(failed)?;
    source.link(&decoder).map_err(failed)?;
    let first = converter.first.clone();
    decoder.connect_pad_added(move |_, pad| {
        // A second stream, such as cover art, has nowhere to go and stays unlinked.
        if let Some(target) = first
            .static_pad("sink")
            .filter(|target| !target.is_linked())
        {
            let _ = pad.link(&target);
        }
    });

    let refused = Arc::new(AtomicBool::new(false));
    let delivered = Arc::new(AtomicU64::new(0));
    let (refusing, counting) = (Arc::clone(&refused), Arc::clone(&delivered));
    converter.on_audio(move |buffer| {
        if refusing.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(map) = buffer.map_readable() {
            counting.fetch_add(map.len() as u64, Ordering::Relaxed);
            if !audio(map.as_slice()) {
                refusing.store(true, Ordering::Relaxed);
            }
        }
    })?;

    let bus = pipeline
        .bus()
        .ok_or_else(|| failed("pipeline has no bus"))?;
    let _stop = StopOnDrop(pipeline.clone());
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|_| failed("the recording did not open"))?;
    loop {
        if refused.load(Ordering::Relaxed) {
            return Ok(());
        }
        let Some(message) = bus.timed_pop_filtered(
            gst::ClockTime::from_mseconds(100),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        ) else {
            continue;
        };
        return match message.view() {
            gst::MessageView::Error(error) => Err(failed(error.error())),
            _ if delivered.load(Ordering::Relaxed) == 0 => {
                Err(failed("the recording has no audio"))
            }
            _ => Ok(()),
        };
    }
}

/// Releases the elements of a pipeline that ran to its end or failed.
struct StopOnDrop(gst::Pipeline);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

/// Elements that turn any audio into the samples recognition hears.
struct Converter {
    first: gst::Element,
    output: gst::Element,
}

impl Converter {
    fn add_to(pipeline: &gst::Pipeline) -> Result<Self, CaptureError> {
        let first = element("audioconvert")?;
        let resample = element("audioresample")?;
        let output = mono_filter(SPEECH_SAMPLE_RATE)?;
        let sink = discard()?;
        let chain = [&first, &resample, &output, &sink];
        pipeline.add_many(chain).map_err(failed)?;
        gst::Element::link_many(chain).map_err(failed)?;
        Ok(Self { first, output })
    }

    /// Calls `visit` with every buffer of converted audio.
    fn on_audio(
        &self,
        visit: impl FnMut(&gst::BufferRef) + Send + 'static,
    ) -> Result<(), CaptureError> {
        let pad = self
            .output
            .static_pad("src")
            .ok_or_else(|| failed("capsfilter has no src pad"))?;
        let visit = Mutex::new(visit);
        pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, info| {
                let mut visit = visit.lock().unwrap_or_else(PoisonError::into_inner);
                each_buffer(info, &mut *visit);
                gst::PadProbeReturn::Ok
            },
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CaptureEvent, VoiceCapture};
    use std::time::Duration;

    fn test_source() -> gst::Element {
        init().expect("GStreamer initializes");
        gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .expect("audiotestsrc exists")
    }

    fn collector() -> (AudioSink, Arc<Mutex<Vec<u8>>>) {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink_heard = Arc::clone(&heard);
        let sink: AudioSink = Box::new(move |audio| {
            sink_heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(audio);
            true
        });
        (sink, heard)
    }

    /// Seconds of audio in `bytes`.
    fn seconds(bytes: usize) -> f64 {
        bytes as f64 / 2.0 / f64::from(SPEECH_SAMPLE_RATE)
    }

    fn recorded_tone(name: &str) -> std::path::PathBuf {
        let events: EventSink = Arc::new(|_| {});
        let capture =
            VoiceCapture::start_with_source(test_source(), None, 1 << 20, events).expect("records");
        std::thread::sleep(Duration::from_millis(700));
        let path = std::env::temp_dir().join(format!("ganbaru-{name}-{}.ogg", std::process::id()));
        std::fs::write(&path, capture.finish().expect("finishes")).expect("writes the recording");
        path
    }

    #[test]
    fn a_microphone_delivers_recognition_audio_and_levels() {
        let (audio, heard) = collector();
        let peak = Arc::new(Mutex::new(0.0_f32));
        let loudest = Arc::clone(&peak);
        let events: EventSink = Arc::new(move |event| {
            if let CaptureEvent::Level { level, .. } = event {
                let mut peak = loudest.lock().unwrap_or_else(PoisonError::into_inner);
                *peak = peak.max(level);
            }
        });
        let capture =
            SpeechCapture::start_with_source(test_source(), None, audio, events).expect("starts");
        std::thread::sleep(Duration::from_millis(600));
        drop(capture);
        let length = seconds(heard.lock().unwrap_or_else(PoisonError::into_inner).len());
        assert!((0.2..1.0).contains(&length), "{length} s in about 0.6 s");
        assert!(*peak.lock().unwrap_or_else(PoisonError::into_inner) > 0.1);
    }

    #[test]
    fn a_recording_decodes_completely() {
        let path = recorded_tone("decode");
        let (audio, heard) = collector();
        let result = decode_speech(&path, audio);
        std::fs::remove_file(&path).expect("removes the recording");
        result.expect("decodes");
        let length = seconds(heard.lock().unwrap_or_else(PoisonError::into_inner).len());
        assert!((0.4..1.2).contains(&length), "{length} s of about 0.7 s");
    }

    #[test]
    fn decoding_stops_when_the_audio_is_refused() {
        let path = recorded_tone("refuse");
        let calls = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&calls);
        let result = decode_speech(
            &path,
            Box::new(move |_| {
                counted.fetch_add(1, Ordering::Relaxed);
                false
            }),
        );
        std::fs::remove_file(&path).expect("removes the recording");
        result.expect("stops without an error");
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_file_without_audio_fails() {
        let path =
            std::env::temp_dir().join(format!("ganbaru-not-audio-{}.ogg", std::process::id()));
        std::fs::write(&path, b"not audio").expect("writes");
        let result = decode_speech(&path, Box::new(|_| true));
        std::fs::remove_file(&path).expect("removes");
        assert!(matches!(result, Err(CaptureError::Failed(_))), "{result:?}");
    }
}
