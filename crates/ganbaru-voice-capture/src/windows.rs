//! The microphone of Windows for speech recognition, for a dictation that no page listens to.

use std::time::Instant;

use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{
    self, BufferSize, BuildStreamError, Device, InputCallbackInfo, PlayStreamError, Stream,
    StreamConfig, StreamError,
};

use crate::level::LevelWindow;
use crate::{
    AudioSink, CaptureError, CaptureEvent, EventSink, SPEECH_SAMPLE_RATE, VoiceInput, input_named,
    is_access_denied, resolve_input, rms_level,
};

/// A microphone that delivers audio for speech recognition. Dropping it releases the microphone.
pub struct SpeechCapture {
    input: VoiceInput,
    _stream: Stream,
}

impl SpeechCapture {
    /// Delivers the audio of the microphone with the name `requested`, or of the default one when
    /// it is gone or not given, to `audio`, and its loudness to `events`.
    ///
    /// # Errors
    ///
    /// Fails when there is no microphone, when Windows keeps apps from it, or when it does not
    /// start.
    pub fn start(
        requested: Option<&str>,
        mut audio: AudioSink,
        events: EventSink,
    ) -> Result<Self, CaptureError> {
        let (device, input) = microphone(requested)?;
        let config = StreamConfig {
            channels: 1,
            // Windows converts from the format of the microphone.
            sample_rate: SPEECH_SAMPLE_RATE.unsigned_abs(),
            buffer_size: BufferSize::Default,
        };
        let lost = EventSink::clone(&events);
        let mut window = LevelWindow::default();
        let mut delivered = 0_u64;
        let mut bytes = Vec::new();
        let stream = device
            .build_input_stream(
                &config,
                move |samples: &[i16], _: &InputCallbackInfo| {
                    bytes.clear();
                    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
                    delivered += bytes.len() as u64;
                    let level = rms_level(samples.iter().copied());
                    if let Some(level) = window.record(level, Instant::now()) {
                        events(CaptureEvent::Level {
                            level,
                            bytes: delivered,
                        });
                    }
                    // The owner stops the microphone when recognition ended.
                    audio(&bytes);
                },
                move |error| {
                    // A late read loses a moment of audio, not the microphone.
                    if !matches!(error, StreamError::BufferUnderrun) {
                        lost(CaptureEvent::Failed);
                    }
                },
                None,
            )
            .map_err(not_built)?;
        stream.play().map_err(not_started)?;
        Ok(Self {
            input,
            _stream: stream,
        })
    }

    /// The microphone this capture hears.
    pub fn input(&self) -> Option<&VoiceInput> {
        Some(&self.input)
    }
}

/// The microphone to hear, with its name.
fn microphone(requested: Option<&str>) -> Result<(Device, VoiceInput), CaptureError> {
    let host = cpal::default_host();
    let default = host
        .default_input_device()
        .and_then(|device| device.id().ok());
    let mut listed: Vec<(Device, VoiceInput)> = host
        .input_devices()
        .map_err(|error| CaptureError::Failed(error.to_string()))?
        .filter_map(|device| {
            let id = device.id().ok()?;
            let input = VoiceInput {
                id: id.to_string(),
                label: friendly_name(&device)?,
                is_default: default.as_ref() == Some(&id),
            };
            Some((device, input))
        })
        .collect();
    let inputs: Vec<VoiceInput> = listed.iter().map(|(_, input)| input.clone()).collect();
    let picked = requested
        .and_then(|name| input_named(&inputs, name))
        .or_else(|| resolve_input(&inputs, None))
        .ok_or(CaptureError::NoMicrophone)?;
    Ok(listed.swap_remove(picked))
}

/// The name that Windows and its browsers show, such as `Microphone (Realtek Audio)`.
fn friendly_name(device: &Device) -> Option<String> {
    let description = device.description().ok()?;
    // The full name is an extra line when it says more than the short one.
    let full = description
        .extended()
        .iter()
        .find(|line| line.starts_with(description.name()));
    Some(full.map_or_else(|| description.name().to_owned(), Clone::clone))
}

fn not_built(error: BuildStreamError) -> CaptureError {
    match error {
        BuildStreamError::DeviceNotAvailable => CaptureError::NoMicrophone,
        other => refused(&other.to_string()),
    }
}

fn not_started(error: PlayStreamError) -> CaptureError {
    match error {
        PlayStreamError::DeviceNotAvailable => CaptureError::NoMicrophone,
        other => refused(&other.to_string()),
    }
}

fn refused(detail: &str) -> CaptureError {
    if is_access_denied(detail) {
        CaptureError::Denied
    } else {
        CaptureError::Failed(detail.to_owned())
    }
}
