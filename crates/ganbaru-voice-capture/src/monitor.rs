//! What every running microphone pipeline reports: the loudness of the voice, the size of the
//! audio so far, and how the pipeline ended.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::level::LevelWindow;
use crate::pipeline::failed;
use crate::{CaptureError, CaptureEvent, EventSink, rms_level};

/// How often the bus watcher checks whether the capture ended.
const BUS_POLL: Duration = Duration::from_millis(100);

/// State the streaming threads and the bus watcher share with one capture.
pub(crate) struct Monitor {
    bytes: AtomicU64,
    stopping: AtomicBool,
    level: Mutex<LevelWindow>,
    events: EventSink,
}

impl Monitor {
    pub(crate) fn new(events: EventSink) -> Self {
        Self {
            bytes: AtomicU64::new(0),
            stopping: AtomicBool::new(false),
            level: Mutex::default(),
            events,
        }
    }

    /// Sets the size that level events report.
    pub(crate) fn set_bytes(&self, bytes: u64) {
        self.bytes.store(bytes, Ordering::Relaxed);
    }

    /// Marks an intended stop, after which the end of the pipeline is not a failure.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }

    fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// Measures signed 16-bit audio and reports its level when the last report is old enough.
    pub(crate) fn measure(&self, buffer: &gst::BufferRef) {
        let Ok(map) = buffer.map_readable() else {
            return;
        };
        let samples = map
            .as_slice()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair));
        self.record_level(rms_level(samples));
    }

    fn record_level(&self, level: f32) {
        let level = self
            .level
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(level, Instant::now());
        if let Some(level) = level {
            (self.events)(CaptureEvent::Level {
                level,
                bytes: self.bytes.load(Ordering::Relaxed),
            });
        }
    }
}

/// How a pipeline ended.
pub(crate) enum BusOutcome {
    Ended,
    Failed(String),
}

/// Follows the pipeline until it ends, fails, or is stopped, and reports a failure nobody asked
/// for.
pub(crate) fn watch_bus(
    pipeline: &gst::Pipeline,
    monitor: Arc<Monitor>,
) -> Result<(Receiver<BusOutcome>, JoinHandle<()>), CaptureError> {
    let bus = pipeline
        .bus()
        .ok_or_else(|| failed("pipeline has no bus"))?;
    let (sender, outcome) = mpsc::channel();
    let watcher = std::thread::Builder::new()
        .name("voice-capture-bus".into())
        .spawn(move || {
            while !monitor.is_stopping() {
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
                        if !monitor.is_stopping() {
                            (monitor.events)(CaptureEvent::Failed);
                        }
                        let _ = sender.send(BusOutcome::Failed(error.error().to_string()));
                    }
                    _ => continue,
                }
                return;
            }
        })
        .map_err(failed)?;
    Ok((outcome, watcher))
}
