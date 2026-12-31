//! The recordings that ship inside the app, for places whose people do not sound real when they are
//! generated. Each one is a seamless loop at the sample rate of the generated layers. The executable
//! holds the compressed audio, and a playing layer decodes it as it goes.

use std::io::Cursor;

use ganbaru_music_library::MusicBundledRecording;
use rodio::Decoder;

use super::{SoundscapeError, layer_sources::LoopMedia};

/// The compressed audio of a recording. `assets/soundscapes/README.md` names its origin.
fn audio(recording: MusicBundledRecording) -> &'static [u8] {
    match recording {
        MusicBundledRecording::Cafe => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/soundscapes/cafe.ogg"
            ))
        }
        MusicBundledRecording::ReadingRoom => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/soundscapes/reading-room.ogg"
            ))
        }
    }
}

impl LoopMedia for MusicBundledRecording {
    type Reader = Cursor<&'static [u8]>;

    fn open(&self) -> Result<Decoder<Self::Reader>, SoundscapeError> {
        let audio = audio(*self);
        Decoder::builder()
            .with_data(Cursor::new(audio))
            .with_byte_len(audio.len() as u64)
            .with_seekable(true)
            .with_hint("ogg")
            .build()
            .map_err(|_| SoundscapeError::backend())
    }
}

#[cfg(test)]
mod tests {
    use rodio::Source;

    use super::*;
    use crate::soundscape::layer_sources::{StreamingLoopSource, generated_sample_rate};

    const RECORDINGS: [(MusicBundledRecording, usize); 2] = [
        (MusicBundledRecording::Cafe, 150),
        (MusicBundledRecording::ReadingRoom, 114),
    ];

    #[test]
    fn recordings_start_over_without_a_gap_or_a_click() {
        for (recording, seconds) in RECORDINGS {
            let mut source = StreamingLoopSource::open(recording).unwrap();
            assert_eq!(source.channels().get(), 2);
            assert_eq!(source.sample_rate(), generated_sample_rate());
            let length = 2 * seconds * source.sample_rate().get() as usize;
            let round: Vec<f32> = source.by_ref().take(length).collect();
            let again: Vec<f32> = source.take(9_600).collect();
            assert_eq!(again, round[..9_600], "{recording:?} has another length");
            assert!(round.iter().all(|sample| sample.abs() < 0.9));

            // The same ear hears every second sample.
            let largest_step = |samples: &[f32]| {
                samples
                    .windows(3)
                    .map(|samples| (samples[2] - samples[0]).abs())
                    .fold(0.0_f32, f32::max)
            };
            let seam = [&round[length - 4..], &again[..4]].concat();
            assert!(largest_step(&seam) < 0.03, "{recording:?} clicks");
        }
    }

    #[test]
    fn a_recording_can_start_anywhere_and_still_goes_on() {
        for (recording, seconds) in RECORDINGS {
            let rate = generated_sample_rate().get() as usize;
            let source = StreamingLoopSource::open(recording)
                .unwrap()
                .starting_at(0.75);
            let played: Vec<f32> = source.take(2 * rate * seconds / 2).collect();
            assert_eq!(played.len(), rate * seconds);
            let opening: Vec<f32> = StreamingLoopSource::open(recording)
                .unwrap()
                .take(9_600)
                .collect();
            let restart = played.windows(64).position(|part| *part == opening[..64]);
            let expected = 2 * rate * seconds / 4;
            assert!(
                restart.is_some_and(|at| at.abs_diff(expected) < rate / 10),
                "{recording:?} restarts at {restart:?} instead of {expected}"
            );
        }
    }
}
