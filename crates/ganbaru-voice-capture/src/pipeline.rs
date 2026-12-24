//! The GStreamer capture pipeline: microphone source, conversion to 48 kHz mono, Opus encoding,
//! and Ogg muxing into memory, with level events measured on the raw audio before voice cleanup.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::cleanup::VoiceCleanup;
use crate::{
    CAPTURE_BITRATE, CAPTURE_SAMPLE_RATE, CaptureError, CaptureEvent, DeviceCandidate,
    LEVEL_INTERVAL_MS, VoiceInput, device_id, resolve_input, rms_level, select_inputs,
};

/// How long finishing waits for the muxer to write its last page.
const FINISH_TIMEOUT: Duration = Duration::from_secs(3);
/// How often the bus watcher checks whether the capture ended.
const BUS_POLL: Duration = Duration::from_millis(100);
/// Device class GStreamer providers use for audio inputs.
const AUDIO_SOURCE_CLASS: &str = "Audio/Source";
/// Type name of devices from the PulseAudio provider.
const PULSE_DEVICE_TYPE: &str = "GstPulseDevice";

/// Receives capture events on GStreamer streaming threads.
pub type EventSink = Arc<dyn Fn(CaptureEvent) + Send + Sync>;

fn init() -> Result<(), CaptureError> {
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

fn element(factory: &str) -> Result<gst::Element, CaptureError> {
    gst::ElementFactory::make(factory).build().map_err(|_| {
        CaptureError::Unavailable(format!("the GStreamer element {factory} is missing"))
    })
}

fn failed(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::Failed(error.to_string())
}

/// State the streaming threads and the bus watcher share with the capture.
struct Shared {
    bytes: Mutex<Vec<u8>>,
    byte_count: AtomicU64,
    /// Encoded bytes beyond this are dropped; the caller finishes before reaching it.
    max_bytes: u64,
    overflowed: AtomicBool,
    stopping: AtomicBool,
    level: Mutex<LevelWindow>,
    events: EventSink,
}

/// The loudest audio since the last level event.
struct LevelWindow {
    peak: f32,
    last_sent: Option<Instant>,
}

impl Shared {
    fn record_level(&self, level: f32) {
        let mut window = self.level.lock().unwrap_or_else(PoisonError::into_inner);
        window.peak = window.peak.max(level);
        let due = window
            .last_sent
            .is_none_or(|sent| sent.elapsed() >= Duration::from_millis(LEVEL_INTERVAL_MS));
        if !due {
            return;
        }
        let peak = window.peak;
        window.peak = 0.0;
        window.last_sent = Some(Instant::now());
        drop(window);
        (self.events)(CaptureEvent::Level {
            level: peak,
            bytes: self.byte_count.load(Ordering::Relaxed),
        });
    }

    fn append(&self, data: &[u8]) {
        let mut bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        if (bytes.len() + data.len()) as u64 > self.max_bytes {
            self.overflowed.store(true, Ordering::Relaxed);
            return;
        }
        bytes.extend_from_slice(data);
        self.byte_count.store(bytes.len() as u64, Ordering::Relaxed);
    }
}

fn measure(shared: &Shared, buffer: &gst::BufferRef) {
    let Ok(map) = buffer.map_readable() else {
        return;
    };
    let samples = map
        .as_slice()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair));
    shared.record_level(rms_level(samples));
}

/// Measures the raw audio of one buffer, then replaces it with cleaned audio.
fn measure_and_clean(shared: &Shared, cleanup: &Mutex<VoiceCleanup>, buffer: &mut gst::BufferRef) {
    measure(shared, buffer);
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

fn collect(shared: &Shared, buffer: &gst::BufferRef) {
    if let Ok(map) = buffer.map_readable() {
        shared.append(map.as_slice());
    }
}

/// Calls `visit` with every buffer a probe sees, single or in a list.
fn each_buffer(info: &gst::PadProbeInfo, mut visit: impl FnMut(&gst::BufferRef)) {
    match &info.data {
        Some(gst::PadProbeData::Buffer(buffer)) => visit(buffer),
        Some(gst::PadProbeData::BufferList(list)) => list.iter().for_each(visit),
        _ => {}
    }
}

/// What the bus watcher saw last.
enum BusOutcome {
    Ended,
    Failed(String),
}

/// One running capture. Dropping it stops the pipeline and discards the audio.
pub struct VoiceCapture {
    pipeline: gst::Pipeline,
    shared: Arc<Shared>,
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
        let inputs = listed_inputs()?;
        let plain: Vec<VoiceInput> = inputs.iter().map(|listed| listed.input.clone()).collect();
        let index = resolve_input(&plain, requested).ok_or(CaptureError::NoMicrophone)?;
        let listed = &inputs[index];
        let source = listed
            .device
            .create_element(None)
            .map_err(|error| failed(format!("microphone source: {error}")))?;
        Self::start_with_source(source, Some(listed.input.clone()), max_bytes, events)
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
        let raw = gst::ElementFactory::make("capsfilter")
            .property(
                "caps",
                gst::Caps::builder("audio/x-raw")
                    .field("format", "S16LE")
                    .field("layout", "interleaved")
                    .field("channels", 1_i32)
                    .field("rate", CAPTURE_SAMPLE_RATE)
                    .build(),
            )
            .build()
            .map_err(|_| {
                CaptureError::Unavailable("the GStreamer element capsfilter is missing".into())
            })?;
        let encoder = element("opusenc")?;
        encoder.set_property("bitrate", CAPTURE_BITRATE);
        let muxer = element("oggmux")?;
        let sink = element("fakesink")?;
        sink.set_property("sync", false);
        sink.set_property("async", false);

        let pipeline = gst::Pipeline::new();
        let chain = [&source, &convert, &resample, &raw, &encoder, &muxer, &sink];
        pipeline.add_many(chain).map_err(failed)?;
        gst::Element::link_many(chain).map_err(failed)?;

        let shared = Arc::new(Shared {
            bytes: Mutex::new(Vec::new()),
            byte_count: AtomicU64::new(0),
            max_bytes,
            overflowed: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            level: Mutex::new(LevelWindow {
                peak: 0.0,
                last_sent: None,
            }),
            events,
        });
        let raw_pad = raw
            .static_pad("src")
            .ok_or_else(|| failed("capsfilter has no src pad"))?;
        let level_shared = Arc::clone(&shared);
        let cleanup = Mutex::new(VoiceCleanup::new());
        raw_pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, info| {
                each_buffer_mut(info, |buffer| {
                    measure_and_clean(&level_shared, &cleanup, buffer);
                });
                gst::PadProbeReturn::Ok
            },
        );
        let muxed_pad = muxer
            .static_pad("src")
            .ok_or_else(|| failed("oggmux has no src pad"))?;
        let data_shared = Arc::clone(&shared);
        muxed_pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, info| {
                each_buffer(info, |buffer| collect(&data_shared, buffer));
                gst::PadProbeReturn::Ok
            },
        );

        let bus = pipeline
            .bus()
            .ok_or_else(|| failed("pipeline has no bus"))?;
        let (sender, outcome) = mpsc::channel();
        let watched = Arc::clone(&shared);
        let watcher = std::thread::Builder::new()
            .name("voice-capture-bus".into())
            .spawn(move || {
                while !watched.stopping.load(Ordering::Relaxed) {
                    let Some(message) = bus.timed_pop_filtered(
                        gst::ClockTime::from_mseconds(BUS_POLL.as_millis() as u64),
                        &[gst::MessageType::Eos, gst::MessageType::Error],
                    ) else {
                        continue;
                    };
                    match message.view() {
                        gst::MessageView::Eos(_) => {
                            let _ = sender.send(BusOutcome::Ended);
                        }
                        gst::MessageView::Error(error) => {
                            if !watched.stopping.load(Ordering::Relaxed) {
                                (watched.events)(CaptureEvent::Failed);
                            }
                            let _ = sender.send(BusOutcome::Failed(error.error().to_string()));
                        }
                        _ => continue,
                    }
                    return;
                }
            })
            .map_err(failed)?;

        let capture = Self {
            pipeline,
            shared,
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
        if self.shared.overflowed.load(Ordering::Relaxed) {
            return Err(CaptureError::TooLarge);
        }
        Ok(std::mem::take(
            &mut *self
                .shared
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
        self.shared.stopping.store(true, Ordering::Relaxed);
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
