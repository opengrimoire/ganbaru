//! Microphone listing and voice capture on Linux, for Quick note recordings and for dictation.
//!
//! WebKitGTK records media through GStreamer muxers that many distributions do not ship in a
//! working state (WebM and Ogg recording need GStreamer 1.24.9, and its MP4 fallback writes
//! nothing on some systems), so the Linux app captures voice natively: the GStreamer source of the
//! chosen microphone, converted to 48 kHz mono, cleaned of rumble and steady background noise the
//! way browsers clean microphone audio, encoded as Opus, and muxed into Ogg in memory. Only
//! core GStreamer and elements of `gst-plugins-base` are needed beyond the microphone source.
//!
//! Speech recognition gets 16 kHz mono audio without that cleanup, straight from the microphone or
//! decoded from a recording.
//!
//! The listing and selection rules here are pure; the GStreamer pipeline exists on Linux only.

use serde::Serialize;

#[cfg(target_os = "linux")]
mod cleanup;
#[cfg(target_os = "linux")]
mod monitor;
#[cfg(target_os = "linux")]
mod pipeline;
#[cfg(target_os = "linux")]
mod sessions;
#[cfg(target_os = "linux")]
mod speech;

#[cfg(target_os = "linux")]
pub use pipeline::{EventSink, VoiceCapture, list_inputs};
#[cfg(target_os = "linux")]
pub use sessions::VoiceCaptures;
#[cfg(target_os = "linux")]
pub use speech::{AudioSink, SpeechCapture, decode_speech};

/// Sample rate of the encoded recording.
pub const CAPTURE_SAMPLE_RATE: i32 = 48_000;
/// Opus bitrate of the encoded recording; speech stays clear and 30 minutes stay near 14 MB.
pub const CAPTURE_BITRATE: i32 = 64_000;
/// Sample rate of the audio speech recognition hears.
pub const SPEECH_SAMPLE_RATE: i32 = 16_000;
/// Shortest interval between two level events.
pub const LEVEL_INTERVAL_MS: u64 = 50;

/// A microphone the user can record with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInput {
    /// Stable name of the device within this session of the audio server.
    pub id: String,
    /// The name the audio server shows for the device.
    pub label: String,
    /// Whether the audio server records from this device by default.
    pub is_default: bool,
}

/// What a running capture reports.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CaptureEvent {
    /// Loudness of the latest audio, between 0 and 1, and the size of the
    /// audio so far.
    Level { level: f32, bytes: u64 },
    /// The microphone stopped delivering audio, for example because it was unplugged.
    Failed,
}

/// Why capture could not start or finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// GStreamer, or one of the elements capture needs, is not installed.
    Unavailable(String),
    /// The audio server lists no microphone.
    NoMicrophone,
    /// The encoded audio outgrew the byte bound given at start.
    TooLarge,
    /// The pipeline failed while starting or recording.
    Failed(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(detail) => {
                write!(formatter, "voice capture is unavailable: {detail}")
            }
            Self::NoMicrophone => formatter.write_str("no microphone is available"),
            Self::TooLarge => formatter.write_str("the recording outgrew its size bound"),
            Self::Failed(detail) => write!(formatter, "voice capture failed: {detail}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// One audio source a GStreamer device provider reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCandidate {
    /// Whether the PulseAudio provider reported it.
    pub pulse: bool,
    /// Whether it records what a speaker plays instead of a microphone.
    pub monitor: bool,
    pub id: String,
    pub label: String,
    pub is_default: bool,
}

/// Picks the microphones to offer, as indexes into `candidates`.
///
/// PulseAudio devices win when any exist: on PipeWire systems the same microphones also appear
/// through the PipeWire provider, and `pulsesrc` through `pipewire-pulse` is the capture path
/// browsers use. Speaker monitors and repeated ids are dropped, and the default device comes first.
pub fn select_inputs(candidates: &[DeviceCandidate]) -> Vec<usize> {
    let has_pulse = candidates
        .iter()
        .any(|candidate| candidate.pulse && !candidate.monitor);
    let mut picked: Vec<usize> = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        if candidate.monitor || (has_pulse && !candidate.pulse) {
            continue;
        }
        if picked
            .iter()
            .any(|&other| candidates[other].id == candidate.id)
        {
            continue;
        }
        picked.push(index);
    }
    picked.sort_by_key(|&index| !candidates[index].is_default);
    picked
}

/// The input to record with: the requested one while it exists, else the default, else the first.
pub fn resolve_input(inputs: &[VoiceInput], requested: Option<&str>) -> Option<usize> {
    requested
        .and_then(|id| inputs.iter().position(|input| input.id == id))
        .or_else(|| inputs.iter().position(|input| input.is_default))
        .or(if inputs.is_empty() { None } else { Some(0) })
}

/// The id a device keeps while the audio server runs: its server name when the provider reports
/// one, else its label.
pub fn device_id(internal_name: Option<&str>, node_name: Option<&str>, label: &str) -> String {
    [internal_name, node_name]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or(label)
        .to_owned()
}

/// Loudness of signed 16-bit samples between 0 and 1, as root mean square of full scale.
pub fn rms_level(samples: impl IntoIterator<Item = i16>) -> f32 {
    let mut count = 0_u64;
    let mut sum = 0_f64;
    for sample in samples {
        let value = f64::from(sample) / 32_768.0;
        sum += value * value;
        count += 1;
    }
    if count == 0 {
        return 0.0;
    }
    // The cast narrows a value already within 0 to 1.
    ((sum / count as f64).sqrt().min(1.0)) as f32
}

#[cfg(test)]
mod tests;
