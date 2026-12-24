//! Voice cleanup applied before encoding: a low-cut filter for rumble and hum, then RNNoise noise
//! suppression for steady background sound such as fans and heaters. Browsers apply comparable
//! processing to microphone audio, and GStreamer's own `webrtcdsp` is missing from common
//! distributions, so the capture does it here.

use std::collections::VecDeque;
use std::f64::consts::PI;

use nnnoiseless::DenoiseState;

use crate::CAPTURE_SAMPLE_RATE;

/// Frequency below which the low-cut filter removes sound; speech carries little energy under it.
pub const LOW_CUT_HZ: f64 = 80.0;
/// Samples RNNoise processes at a time: 10 ms at 48 kHz, which is also the delay cleanup adds.
pub const CLEANUP_FRAME: usize = DenoiseState::FRAME_SIZE;

/// Second-order Butterworth high-pass filter in transposed direct form II.
pub struct LowCut {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl LowCut {
    /// A filter that removes sound below `cutoff_hz` from audio sampled at `sample_rate`.
    pub fn new(cutoff_hz: f64, sample_rate: f64) -> Self {
        let omega = 2.0 * PI * cutoff_hz / sample_rate;
        let alpha = omega.sin() / std::f64::consts::SQRT_2;
        let cos = omega.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + cos) / 2.0 / a0,
            b1: -(1.0 + cos) / a0,
            b2: (1.0 + cos) / 2.0 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Filters one sample.
    pub fn process(&mut self, sample: f64) -> f64 {
        let output = self.b0 * sample + self.z1;
        self.z1 = self.b1 * sample - self.a1 * output + self.z2;
        self.z2 = self.b2 * sample - self.a2 * output;
        output
    }
}

/// Cleans 48 kHz mono 16-bit audio in place, whatever sizes its buffers arrive in.
///
/// RNNoise needs whole frames, so the output trails the input by one frame and the last frame of
/// a capture is not written. The first two frames are silence, which hides RNNoise's fade-in.
pub struct VoiceCleanup {
    low_cut: LowCut,
    denoise: Box<DenoiseState<'static>>,
    pending: Vec<f32>,
    ready: VecDeque<i16>,
    frame_out: Vec<f32>,
    warmed_up: bool,
}

impl Default for VoiceCleanup {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceCleanup {
    /// Cleanup for a new capture.
    pub fn new() -> Self {
        Self {
            low_cut: LowCut::new(LOW_CUT_HZ, f64::from(CAPTURE_SAMPLE_RATE)),
            denoise: DenoiseState::new(),
            pending: Vec::with_capacity(CLEANUP_FRAME),
            ready: std::iter::repeat_n(0, CLEANUP_FRAME).collect(),
            frame_out: vec![0.0; CLEANUP_FRAME],
            warmed_up: false,
        }
    }

    /// Replaces `samples` with cleaned audio delayed by one frame.
    pub fn process(&mut self, samples: &mut [i16]) {
        for sample in samples.iter_mut() {
            // RNNoise works on floats at 16-bit scale; the cast narrows a filtered sample.
            self.pending
                .push(self.low_cut.process(f64::from(*sample)) as f32);
            if self.pending.len() == CLEANUP_FRAME {
                self.clean_frame();
            }
            *sample = self.ready.pop_front().unwrap_or(0);
        }
    }

    fn clean_frame(&mut self) {
        self.denoise
            .process_frame(&mut self.frame_out, &self.pending);
        self.pending.clear();
        // The first frame carries RNNoise's fade-in, so it stays silent.
        let warmed_up = std::mem::replace(&mut self.warmed_up, true);
        self.ready.extend(self.frame_out.iter().map(|&value| {
            if warmed_up {
                // The cast saturates a value already rounded and clamped to the 16-bit range.
                value
                    .round()
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
            } else {
                0
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = CAPTURE_SAMPLE_RATE as usize;

    fn rms(samples: &[i16]) -> f64 {
        let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
        (sum / samples.len() as f64).sqrt()
    }

    fn sine(frequency: f64, amplitude: f64, seconds: f64) -> Vec<i16> {
        (0..(RATE as f64 * seconds) as usize)
            .map(|index| {
                let phase = 2.0 * PI * frequency * index as f64 / RATE as f64;
                (amplitude * phase.sin()).round() as i16
            })
            .collect()
    }

    /// Deterministic noise from a linear congruential generator, smoothed by a one-pole low-pass
    /// filter so most of its energy sits in the audible band, like fan or heater noise.
    fn noise(amplitude: f64, seconds: f64) -> Vec<i16> {
        let mut state = 0x2545_f491_u32;
        let mut smoothed = 0.0;
        (0..(RATE as f64 * seconds) as usize)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let unit = f64::from(state >> 8) / f64::from(1_u32 << 24) * 2.0 - 1.0;
                smoothed += 0.3 * (unit - smoothed);
                (amplitude * smoothed).round() as i16
            })
            .collect()
    }

    #[test]
    fn the_low_cut_removes_a_steady_offset_and_keeps_speech_frequencies() {
        let mut filter = LowCut::new(LOW_CUT_HZ, RATE as f64);
        let settled: Vec<f64> = (0..RATE).map(|_| filter.process(8_000.0)).collect();
        assert!(settled[RATE / 2..].iter().all(|value| value.abs() < 1.0));

        let mut filter = LowCut::new(LOW_CUT_HZ, RATE as f64);
        let tone = sine(1_000.0, 10_000.0, 1.0);
        let filtered: Vec<i16> = tone
            .iter()
            .map(|&sample| filter.process(f64::from(sample)).round() as i16)
            .collect();
        let ratio = rms(&filtered[RATE / 2..]) / rms(&tone[RATE / 2..]);
        assert!((0.98..=1.01).contains(&ratio), "1 kHz kept at {ratio}");

        let mut filter = LowCut::new(LOW_CUT_HZ, RATE as f64);
        let hum = sine(30.0, 10_000.0, 1.0);
        let filtered: Vec<i16> = hum
            .iter()
            .map(|&sample| filter.process(f64::from(sample)).round() as i16)
            .collect();
        let ratio = rms(&filtered[RATE / 2..]) / rms(&hum[RATE / 2..]);
        assert!(ratio < 0.2, "30 Hz hum kept at {ratio}");
    }

    #[test]
    fn cleaned_audio_does_not_depend_on_buffer_sizes() {
        let input = noise(3_000.0, 0.5);
        let mut whole = input.clone();
        VoiceCleanup::new().process(&mut whole);

        let mut chunked = input.clone();
        let mut cleanup = VoiceCleanup::new();
        for chunk in chunked.chunks_mut(333) {
            cleanup.process(chunk);
        }
        assert_eq!(whole, chunked);
        assert_eq!(whole.len(), input.len());
        assert!(whole[..2 * CLEANUP_FRAME].iter().all(|&sample| sample == 0));
    }

    #[test]
    fn steady_background_noise_is_suppressed() {
        // A faint hiss loses about half its loudness and a clearly audible one nearly all of it.
        for (amplitude, most_kept) in [(500.0, 0.5), (3_000.0, 0.05)] {
            let input = noise(amplitude, 3.0);
            let mut cleaned = input.clone();
            VoiceCleanup::new().process(&mut cleaned);
            let ratio = rms(&cleaned[2 * RATE..]) / rms(&input[2 * RATE..]);
            assert!(ratio < most_kept, "noise at {amplitude} kept at {ratio}");
        }
    }

    #[test]
    fn silence_stays_silent() {
        let mut samples = vec![0_i16; RATE];
        VoiceCleanup::new().process(&mut samples);
        assert!(samples.iter().all(|&sample| sample == 0));
    }
}
