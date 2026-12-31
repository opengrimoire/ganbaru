//! The sounds of single layers: generated ones and loops of recordings or local files, all with
//! levels that can vary on their own while they play.

use std::{
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use ganbaru_soundscape_synthesis::{
    BLOCK_FRAMES, Block, Generator, LayerKind, SAMPLE_RATE, Variation, gain,
};
use rodio::{ChannelCount, Decoder, SampleRate, Source};

use super::SoundscapeError;

const GENERATED_CHANNELS: ChannelCount = ChannelCount::new(2).unwrap();
/// Seconds that one level step of a varied loop covers, close to one generated block.
const LOOP_STEP_SECONDS: f32 = 1.0 / 375.0;
/// Time a layer takes to come close to an amount of variation that the listener just chose.
const DIAL_SECONDS: f32 = 0.15;
/// Time a varied loop takes to come close to a higher level, also after a loud moment held it down.
const LOOP_RISE_SECONDS: f32 = 0.12;

/// A setting of one playing layer. The engine turns it while the audio thread reads it, so a change
/// never restarts the layer.
#[derive(Clone)]
pub(super) struct Dial(Arc<AtomicU32>);

impl Dial {
    pub(super) fn new(value: f64) -> Self {
        let dial = Self(Arc::new(AtomicU32::new(0)));
        dial.set(value);
        dial
    }

    pub(super) fn set(&self, value: f64) {
        self.0.store((value as f32).to_bits(), Ordering::Relaxed);
    }

    fn value(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// The level of one layer as it varies over time.
struct VaryingLevel {
    variation: Variation,
    /// How much the level varies, from 0 to 1.
    dial: Dial,
    /// Amount in use, which follows the dial without a jump.
    amount: f32,
}

impl VaryingLevel {
    fn new(seed: u64, dial: Dial) -> Self {
        Self {
            variation: Variation::new(seed),
            amount: dial.value(),
            dial,
        }
    }

    /// Advances by a short time and returns the amplitude relative to the usual one.
    fn advance(&mut self, seconds: f32) -> f32 {
        let wanted = self.dial.value();
        self.amount += (wanted - self.amount) * (seconds / DIAL_SECONDS).min(1.0);
        gain(self.variation.advance(seconds, self.amount))
    }
}

/// A sound that the app generates while it plays.
pub(super) struct GeneratedSource {
    generator: Generator,
    level: VaryingLevel,
    /// Seconds that a sound which comes now and then rests on average.
    pause: Dial,
    block: Block,
    /// Next sample of the block, counted over both ears.
    position: usize,
}

impl GeneratedSource {
    pub(super) fn new(kind: LayerKind, seed: u64, variation: Dial, pause: Dial) -> Self {
        Self {
            generator: Generator::new(kind, seed),
            level: VaryingLevel::new(seed, variation),
            pause,
            block: [[0.0; 2]; BLOCK_FRAMES],
            position: BLOCK_FRAMES * usize::from(GENERATED_CHANNELS.get()),
        }
    }
}

impl Iterator for GeneratedSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let samples = self.block.as_flattened();
        if let Some(sample) = samples.get(self.position) {
            self.position += 1;
            return Some(*sample);
        }
        let seconds = BLOCK_FRAMES as f32 / SAMPLE_RATE as f32;
        let strength = self.level.advance(seconds);
        self.generator.set_pause(self.pause.value());
        self.generator.render(&mut self.block, strength);
        self.position = 1;
        Some(self.block[0][0])
    }
}

impl Source for GeneratedSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        GENERATED_CHANNELS
    }
    fn sample_rate(&self) -> SampleRate {
        generated_sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Audio that a loop opens from its beginning every time it starts over.
pub(super) trait LoopMedia {
    type Reader: Read + Seek + Send + Sync + 'static;

    fn open(&self) -> Result<Decoder<Self::Reader>, SoundscapeError>;
}

/// A sound file of the user, by its absolute path.
pub(super) struct LocalFile(String);

impl LocalFile {
    pub(super) fn new(path: &str) -> Self {
        Self(path.to_string())
    }
}

impl LoopMedia for LocalFile {
    type Reader = BufReader<File>;

    fn open(&self) -> Result<Decoder<Self::Reader>, SoundscapeError> {
        let path = Path::new(&self.0);
        require_regular_file(path)?;
        let file = File::open(path).map_err(|_| SoundscapeError::local_file())?;
        Decoder::try_from(file).map_err(|_| SoundscapeError::local_file())
    }
}

/// Audio that starts again whenever it ends.
pub(super) struct StreamingLoopSource<M: LoopMedia> {
    media: M,
    decoder: Decoder<M::Reader>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

impl<M: LoopMedia> StreamingLoopSource<M> {
    pub(super) fn open(media: M) -> Result<Self, SoundscapeError> {
        let decoder = media.open()?;
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        Ok(Self {
            media,
            decoder,
            channels,
            sample_rate,
        })
    }

    /// Moves to a share of the length, from 0 to 1. Audio that cannot seek keeps its position.
    pub(super) fn starting_at(mut self, share: f32) -> Self {
        if let Some(length) = self.decoder.total_duration() {
            let _ = self.decoder.try_seek(length.mul_f32(share));
        }
        self
    }
}

impl<M: LoopMedia> Iterator for StreamingLoopSource<M> {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(sample) = self.decoder.next() {
            return Some(sample);
        }
        self.decoder = self.media.open().ok()?;
        self.decoder.next()
    }
}

impl<M: LoopMedia> Source for StreamingLoopSource<M> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// A short stretch of a loop with the most it can be raised before it would clip.
#[derive(Default)]
struct Stretch {
    samples: Vec<f32>,
    headroom: f32,
}

impl Stretch {
    fn read(
        &mut self,
        source: &mut impl Iterator<Item = f32>,
        frames: usize,
        channels: ChannelCount,
    ) {
        self.samples.clear();
        self.samples
            .extend(source.take(frames * usize::from(channels.get())));
        let peak = self
            .samples
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        // Sound that is already at full scale keeps its own level.
        self.headroom = if peak > 0.0 {
            (1.0 / peak).max(1.0)
        } else {
            f32::INFINITY
        };
    }

    /// Applies a gain that moves evenly from `start` to `end`.
    fn glide(&mut self, start: f32, end: f32, frames: usize, channels: ChannelCount) {
        let step = (end - start) / frames as f32;
        let sounding = self.samples.chunks_mut(usize::from(channels.get()));
        for (index, frame) in sounding.enumerate() {
            let gain = start + step * (index + 1) as f32;
            for sample in frame {
                *sample *= gain;
            }
        }
    }
}

/// Plays another source with a level that varies on its own. Without variation every sample passes
/// unchanged. It reads one stretch ahead, so a swell is held back before a loud moment and the sound
/// never clips.
pub(super) struct VariedSource<S> {
    inner: S,
    level: VaryingLevel,
    current: Stretch,
    upcoming: Stretch,
    /// Next sample of the current stretch.
    position: usize,
    channels: ChannelCount,
    sample_rate: SampleRate,
    /// Gain at the end of the current stretch.
    gain: f32,
}

impl<S: Source> VariedSource<S> {
    pub(super) fn new(mut inner: S, seed: u64, dial: Dial) -> Self {
        let (channels, sample_rate) = (inner.channels(), inner.sample_rate());
        let mut upcoming = Stretch::default();
        upcoming.read(&mut inner, stretch_frames(sample_rate), channels);
        Self {
            inner,
            level: VaryingLevel::new(seed, dial),
            current: Stretch::default(),
            upcoming,
            position: 0,
            channels,
            sample_rate,
            gain: 1.0,
        }
    }

    /// Moves to the next stretch and glides its gain to the level wanted at its end.
    fn advance(&mut self) {
        std::mem::swap(&mut self.current, &mut self.upcoming);
        let frames = stretch_frames(self.sample_rate);
        self.upcoming.read(&mut self.inner, frames, self.channels);
        self.position = 0;
        let start = self.gain;
        let mut wanted = self.level.advance(LOOP_STEP_SECONDS);
        if wanted > start {
            wanted = start + (wanted - start) * (LOOP_STEP_SECONDS / LOOP_RISE_SECONDS);
        }
        // Both ends of the glide fit this stretch: its start was held to this headroom a step ago.
        self.gain = wanted
            .min(self.current.headroom)
            .min(self.upcoming.headroom);
        self.current.glide(start, self.gain, frames, self.channels);
    }
}

fn stretch_frames(sample_rate: SampleRate) -> usize {
    (sample_rate.get() as f32 * LOOP_STEP_SECONDS).max(1.0) as usize
}

impl<S: Source> Iterator for VariedSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.position == self.current.samples.len() {
            self.advance();
        }
        let sample = self.current.samples.get(self.position)?;
        self.position += 1;
        Some(*sample)
    }
}

impl<S: Source> Source for VariedSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Refuses anything but a regular file. `stat` comes first so a FIFO or device never blocks the
/// worker in `open`.
#[cfg(desktop)]
fn require_regular_file(path: &Path) -> Result<(), SoundscapeError> {
    crate::path_authority::path_key(path).map_err(|_| SoundscapeError::local_file())?;
    crate::path_authority::require_kind(path, crate::path_authority::MusicPathKind::File)
        .map_err(|_| SoundscapeError::local_file())
}

/// Refuses anything but a regular file. `stat` comes first so a FIFO or device never blocks the
/// worker in `open`.
#[cfg(target_os = "android")]
fn require_regular_file(path: &Path) -> Result<(), SoundscapeError> {
    std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|_| ())
        .ok_or_else(SoundscapeError::local_file)
}

/// Sample rate of the sounds that the app generates.
pub(super) fn generated_sample_rate() -> SampleRate {
    SampleRate::new(SAMPLE_RATE).expect("the sample rate of generated sounds is not zero")
}

#[cfg(test)]
mod tests {
    use rodio::buffer::SamplesBuffer;

    use super::*;

    const FILE_RATE: u32 = 44_100;

    /// A stereo tone whose level is `level` except for one loud second out of every five.
    fn tone(seconds: usize, level: f32, loud: f32) -> Vec<f32> {
        let rate = FILE_RATE as usize;
        (0..seconds * rate)
            .flat_map(|frame| {
                let level = if frame / rate % 5 == 4 { loud } else { level };
                let sample = (frame as f32 * 0.05).sin() * level;
                [sample, -sample]
            })
            .collect()
    }

    fn varied(samples: Vec<f32>, dial: &Dial) -> VariedSource<SamplesBuffer> {
        let buffer = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(FILE_RATE).unwrap(),
            samples,
        );
        VariedSource::new(buffer, 8, dial.clone())
    }

    #[cfg(unix)]
    #[test]
    fn local_loops_reject_fifos_and_folders_before_opening_them() {
        let root = std::env::temp_dir().join(format!("soundscape-kind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let fifo = root.join("rain.ogg");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        // Opening the FIFO would block this thread forever; a refusal proves `stat` ran first.
        for path in [
            fifo.as_path(),
            root.as_path(),
            Path::new("relative/rain.ogg"),
        ] {
            assert_eq!(
                LocalFile::new(path.to_str().unwrap()).open().err(),
                Some(SoundscapeError::local_file())
            );
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_without_variation_plays_exactly_as_it_is() {
        let samples = tone(6, 0.4, 1.0);
        let played: Vec<f32> = varied(samples.clone(), &Dial::new(0.0)).collect();
        assert_eq!(played, samples);
    }

    #[test]
    fn a_varied_file_gets_louder_and_quieter_but_never_clips_or_jumps() {
        let samples = tone(120, 0.5, 1.0);
        let played: Vec<f32> = varied(samples.clone(), &Dial::new(1.0)).collect();
        assert_eq!(played.len(), samples.len());
        assert!(played.iter().all(|sample| sample.abs() <= 1.0 + 1e-5));
        let gains: Vec<Option<f32>> = samples
            .iter()
            .zip(&played)
            .map(|(sample, played)| (sample.abs() > 0.2).then(|| played / sample))
            .collect();
        assert!(gains.iter().flatten().any(|gain| *gain > 1.4));
        assert!(gains.iter().flatten().any(|gain| *gain < 0.6));
        // The same ear hears every second sample.
        let largest_step = gains
            .windows(3)
            .filter_map(|gains| Some((gains[2]? - gains[0]?).abs()))
            .fold(0.0, f32::max);
        assert!(largest_step < 0.02, "{largest_step}");
    }

    #[test]
    fn turning_the_dial_changes_a_layer_that_already_plays() {
        let dial = Dial::new(0.0);
        let samples = tone(40, 0.5, 0.5);
        let mut source = varied(samples.clone(), &dial);
        let half = samples.len() / 2;
        let first: Vec<f32> = source.by_ref().take(half).collect();
        assert_eq!(first, samples[..half]);
        dial.set(1.0);
        let second: Vec<f32> = source.collect();
        assert_ne!(second, samples[half..]);
    }

    #[test]
    fn a_generated_layer_plays_without_end_in_both_ears() {
        let dial = Dial::new(1.0);
        let samples: Vec<f32> =
            GeneratedSource::new(LayerKind::RainSteady, 7, dial, Dial::new(30.0))
                .take(2 * SAMPLE_RATE as usize)
                .collect();
        assert_eq!(samples.len(), 2 * SAMPLE_RATE as usize);
        assert!(samples.iter().all(|sample| sample.abs() <= 1.0));
        for ear in 0..2 {
            assert!(
                samples
                    .iter()
                    .skip(ear)
                    .step_by(2)
                    .any(|sample| sample.abs() > 0.05)
            );
        }
    }
}
