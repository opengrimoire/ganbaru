//! The GStreamer capture pipeline: microphone source, conversion to 48 kHz mono, Opus encoding,
//! and Ogg muxing into memory, with level events measured on the raw audio before voice cleanup.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::cleanup::VoiceCleanup;
use crate::monitor::{BusOutcome, Monitor, watch_bus};
use crate::{
    CAPTURE_BITRATE, CAPTURE_SAMPLE_RATE, CaptureError, CaptureEvent, DeviceCandidate, VoiceInput,
    device_id, resolve_input, select_inputs,
};

/// How long finishing waits for the muxer to write its last page.
const FINISH_TIMEOUT: Duration = Duration::from_secs(3);
/// Device class GStreamer providers use for audio inputs.
const AUDIO_SOURCE_CLASS: &str = "Audio/Source";
/// Type name of devices from the PulseAudio provider.
const PULSE_DEVICE_TYPE: &str = "GstPulseDevice";

/// Receives capture events on GStreamer streaming threads.
pub type EventSink = Arc<dyn Fn(CaptureEvent) + Send + Sync>;

pub(crate) fn init() -> Result<(), CaptureError> {
    gst::init().map_err(|error| CaptureError::Unavailable(error.to_string()))
}

/// A listed microphone with the device that creates its source element.
struct ListedInput {
    input: VoiceInput,
    device: gst::Device,
}

fn string_field(properties: Option<&gst::StructureRef>, field: &str) -> Option<String> {
    properties.and_then(|structure| structure.get::<String>(field).ok())
}

fn internal_name(device: &gst::Device) -> Option<String> {
    device.find_property("internal-name")?;
    device.property::<Option<String>>("internal-name")
}

fn candidate(device: &gst::Device) -> DeviceCandidate {
    let properties = device.properties();
    let properties = properties.as_deref();
    let label = device.display_name().to_string();
    DeviceCandidate {
        pulse: device.type_().name() == PULSE_DEVICE_TYPE,
        monitor: string_field(properties, "device.class").as_deref() == Some("monitor"),
        id: device_id(
            internal_name(device).as_deref(),
            string_field(properties, "node.name").as_deref(),
            &label,
        ),
        label,
        is_default: properties
            .and_then(|structure| structure.get::<bool>("is-default").ok())
            .unwrap_or(false),
    }
}

fn listed_inputs() -> Result<Vec<ListedInput>, CaptureError> {
    init()?;
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some(AUDIO_SOURCE_CLASS), None);
    monitor.set_show_all_devices(true);
    monitor
        .start()
        .map_err(|error| CaptureError::Unavailable(error.to_string()))?;
    let devices: Vec<gst::Device> = monitor.devices().into_iter().collect();
    monitor.stop();
    let candidates: Vec<DeviceCandidate> = devices.iter().map(candidate).collect();
    Ok(select_inputs(&candidates)
        .into_iter()
        .map(|index| {
            let candidate = &candidates[index];
            ListedInput {
                input: VoiceInput {
                    id: candidate.id.clone(),
                    label: candidate.label.clone(),
                    is_default: candidate.is_default,
                },
                device: devices[index].clone(),
            }
        })
        .collect())
}

/// The microphones the audio server offers, the default first.
pub fn list_inputs() -> Result<Vec<VoiceInput>, CaptureError> {
    Ok(listed_inputs()?
        .into_iter()
        .map(|listed| listed.input)
        .collect())
}

pub(crate) fn element(factory: &str) -> Result<gst::Element, CaptureError> {
    gst::ElementFactory::make(factory).build().map_err(|_| {
        CaptureError::Unavailable(format!("the GStreamer element {factory} is missing"))
    })
}

pub(crate) fn failed(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::Failed(error.to_string())
}

/// The encoded audio of one capture.
struct Encoded {
    bytes: Mutex<Vec<u8>>,
    /// Encoded bytes beyond this are dropped; the caller finishes before reaching it.
    max_bytes: u64,
    overflowed: AtomicBool,
}

impl Encoded {
    /// Appends muxed bytes and returns the size so far.
    fn append(&self, data: &[u8]) -> u64 {
        let mut bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        if (bytes.len() + data.len()) as u64 > self.max_bytes {
            self.overflowed.store(true, Ordering::Relaxed);
        } else {
            bytes.extend_from_slice(data);
        }
        bytes.len() as u64
    }
}

/// Measures the raw audio of one buffer, then replaces it with cleaned audio.
fn measure_and_clean(
    monitor: &Monitor,
    cleanup: &Mutex<VoiceCleanup>,
    buffer: &mut gst::BufferRef,
) {
    monitor.measure(buffer);
    let Ok(mut map) = buffer.map_writable() else {
        return;
    };
    let mut samples: Vec<i16> = map
        .as_slice()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect();
    cleanup
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .process(&mut samples);
    for (bytes, sample) in map
        .as_mut_slice()
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(samples)
    {
        *bytes = sample.to_le_bytes();
    }
}

/// Calls `visit` with a writable copy of every buffer a probe sees, single or in a list.
fn each_buffer_mut(info: &mut gst::PadProbeInfo, mut visit: impl FnMut(&mut gst::BufferRef)) {
    if let Some(buffer) = info.buffer_mut() {
        visit(buffer.make_mut());
    } else if let Some(list) = info.buffer_list_mut() {
        list.make_mut().foreach_mut(|mut buffer, _| {
            visit(buffer.make_mut());
            ControlFlow::Continue(Some(buffer))
        });
    }
}

fn collect(monitor: &Monitor, encoded: &Encoded, buffer: &gst::BufferRef) {
    if let Ok(map) = buffer.map_readable() {
        monitor.set_bytes(encoded.append(map.as_slice()));
    }
}

/// Calls `visit` with every buffer a probe sees, single or in a list.
pub(crate) fn each_buffer(info: &gst::PadProbeInfo, mut visit: impl FnMut(&gst::BufferRef)) {
    match &info.data {
        Some(gst::PadProbeData::Buffer(buffer)) => visit(buffer),
        Some(gst::PadProbeData::BufferList(list)) => list.iter().for_each(visit),
        _ => {}
    }
}

/// The source element of the requested microphone, or of the default one when it is gone or not
/// given.
pub(crate) fn microphone(
    requested: Option<&str>,
) -> Result<(gst::Element, VoiceInput), CaptureError> {
    let inputs = listed_inputs()?;
    let plain: Vec<VoiceInput> = inputs.iter().map(|listed| listed.input.clone()).collect();
    let index = resolve_input(&plain, requested).ok_or(CaptureError::NoMicrophone)?;
    let listed = &inputs[index];
    let source = listed
        .device
        .create_element(None)
        .map_err(|error| failed(format!("microphone source: {error}")))?;
    Ok((source, listed.input.clone()))
}

/// A filter that makes the converters before it produce signed 16-bit mono audio at `rate`.
pub(crate) fn mono_filter(rate: i32) -> Result<gst::Element, CaptureError> {
    gst::ElementFactory::make("capsfilter")
        .property(
            "caps",
            gst::Caps::builder("audio/x-raw")
                .field("format", "S16LE")
                .field("layout", "interleaved")
                .field("channels", 1_i32)
                .field("rate", rate)
                .build(),
        )
        .build()
        .map_err(|_| {
            CaptureError::Unavailable("the GStreamer element capsfilter is missing".into())
        })
}

/// A sink that takes buffers as fast as they arrive.
pub(crate) fn discard() -> Result<gst::Element, CaptureError> {
    let sink = element("fakesink")?;
    sink.set_property("sync", false);
    sink.set_property("async", false);
    Ok(sink)
}

/// One running capture. Dropping it stops the pipeline and discards the audio.
pub struct VoiceCapture {
    pipeline: gst::Pipeline,
    monitor: Arc<Monitor>,
    encoded: Arc<Encoded>,
    outcome: Receiver<BusOutcome>,
    watcher: Option<JoinHandle<()>>,
    input: Option<VoiceInput>,
}

impl VoiceCapture {
    /// Starts capturing from `requested`, or from the default microphone when it is gone or not
    /// given. `max_bytes` bounds the encoded audio kept in memory.
    pub fn start(
        requested: Option<&str>,
        max_bytes: u64,
        events: EventSink,
    ) -> Result<Self, CaptureError> {
        let (source, input) = microphone(requested)?;
        Self::start_with_source(source, Some(input), max_bytes, events)
    }

    /// Starts capturing from a source element, which tests replace with a generated signal.
    pub fn start_with_source(
        source: gst::Element,
        input: Option<VoiceInput>,
        max_bytes: u64,
        events: EventSink,
    ) -> Result<Self, CaptureError> {
        init()?;
        let convert = element("audioconvert")?;
        let resample = element("audioresample")?;
        let raw = mono_filter(CAPTURE_SAMPLE_RATE)?;
        let encoder = element("opusenc")?;
        encoder.set_property("bitrate", CAPTURE_BITRATE);
        let muxer = element("oggmux")?;
        let sink = discard()?;

        let pipeline = gst::Pipeline::new();
        let chain = [&source, &convert, &resample, &raw, &encoder, &muxer, &sink];
        pipeline.add_many(chain).map_err(failed)?;
        gst::Element::link_many(chain).map_err(failed)?;

        let monitor = Arc::new(Monitor::new(events));
        let encoded = Arc::new(Encoded {
            bytes: Mutex::new(Vec::new()),
            max_bytes,
            overflowed: AtomicBool::new(false),
        });
        let raw_pad = raw
            .static_pad("src")
            .ok_or_else(|| failed("capsfilter has no src pad"))?;
        let level_monitor = Arc::clone(&monitor);
        let cleanup = Mutex::new(VoiceCleanup::new());
        raw_pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, info| {
                each_buffer_mut(info, |buffer| {
                    measure_and_clean(&level_monitor, &cleanup, buffer);
                });
                gst::PadProbeReturn::Ok
            },
        );
        let muxed_pad = muxer
            .static_pad("src")
            .ok_or_else(|| failed("oggmux has no src pad"))?;
        let (size_monitor, data) = (Arc::clone(&monitor), Arc::clone(&encoded));
        muxed_pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, info| {
                each_buffer(info, |buffer| collect(&size_monitor, &data, buffer));
                gst::PadProbeReturn::Ok
            },
        );

        let (outcome, watcher) = watch_bus(&pipeline, Arc::clone(&monitor))?;
        let capture = Self {
            pipeline,
            monitor,
            encoded,
            outcome,
            watcher: Some(watcher),
            input,
        };
        capture
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| failed("the microphone did not start"))?;
        Ok(capture)
    }

    /// The microphone this capture records, when it records one.
    pub fn input(&self) -> Option<&VoiceInput> {
        self.input.as_ref()
    }

    /// Stops recording and returns the Ogg Opus bytes, after the muxer writes its last page.
    ///
    /// Fails when the pipeline failed or the audio outgrew the byte bound given at start.
    pub fn finish(mut self) -> Result<Vec<u8>, CaptureError> {
        self.pipeline.send_event(gst::event::Eos::new());
        let outcome = self.outcome.recv_timeout(FINISH_TIMEOUT);
        self.stop();
        match outcome {
            Ok(BusOutcome::Failed(detail)) => return Err(CaptureError::Failed(detail)),
            Ok(BusOutcome::Ended) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(failed("the capture stopped before it finished"));
            }
        }
        if self.encoded.overflowed.load(Ordering::Relaxed) {
            return Err(CaptureError::TooLarge);
        }
        Ok(std::mem::take(
            &mut *self
                .encoded
                .bytes
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        ))
    }

    /// Stops recording and discards the audio.
    pub fn cancel(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.monitor.stop();
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

impl Drop for VoiceCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_source(wave: &str) -> gst::Element {
        init().expect("GStreamer initializes");
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .expect("audiotestsrc exists");
        source.set_property_from_str("wave", wave);
        source
    }

    fn levels() -> (EventSink, Arc<Mutex<Vec<CaptureEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink_seen = Arc::clone(&seen);
        let sink: EventSink = Arc::new(move |event| {
            sink_seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event);
        });
        (sink, seen)
    }

    fn peak(events: &[CaptureEvent]) -> f32 {
        events
            .iter()
            .filter_map(|event| match event {
                CaptureEvent::Level { level, .. } => Some(*level),
                CaptureEvent::Failed => None,
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_finished_capture_is_an_ogg_opus_file_with_level_events() {
        let (sink, seen) = levels();
        let capture = VoiceCapture::start_with_source(test_source("sine"), None, 1 << 20, sink)
            .expect("starts");
        std::thread::sleep(Duration::from_millis(400));
        let bytes = capture.finish().expect("finishes");
        assert_eq!(&bytes[..4], b"OggS");
        assert!(bytes.windows(8).any(|window| window == b"OpusHead"));
        let events = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert!(peak(&events) > 0.1, "a sine wave is loud: {events:?}");
        assert!(!events.contains(&CaptureEvent::Failed));
    }

    #[test]
    fn silence_reports_a_level_of_zero() {
        let (sink, seen) = levels();
        let capture = VoiceCapture::start_with_source(test_source("silence"), None, 1 << 20, sink)
            .expect("starts");
        std::thread::sleep(Duration::from_millis(300));
        capture.finish().expect("finishes");
        let events = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, CaptureEvent::Level { .. }))
        );
        assert_eq!(peak(&events), 0.0);
    }

    #[test]
    fn audio_beyond_the_byte_bound_fails_the_capture() {
        let (sink, _) = levels();
        let capture = VoiceCapture::start_with_source(test_source("white-noise"), None, 64, sink)
            .expect("starts");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(capture.finish(), Err(CaptureError::TooLarge));
    }

    #[test]
    fn a_cancelled_capture_releases_the_pipeline() {
        let (sink, _) = levels();
        let capture = VoiceCapture::start_with_source(test_source("sine"), None, 1 << 20, sink)
            .expect("starts");
        let pipeline = capture.pipeline.clone();
        capture.cancel();
        assert_eq!(pipeline.current_state(), gst::State::Null);
    }
}
