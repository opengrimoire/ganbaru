//! The sound of countless drops, rendered at a cost that does not depend on how many fall.

use std::f32::consts::{PI, TAU};

use crate::dsp::{
    Arrivals, Block, Frame, RATE, Random, Wander, decay_per_frame, from_decibels, pan_gains,
};
use crate::lanes::{LANES, Lanes, NoiseLanes};

/// Width of the two filters in a row that make a band. Neighbours about an octave apart overlap into
/// an even spectrum, yet stay apart enough to jump at different moments.
const BAND_Q: f32 = 0.8;
/// Mean square of noise spread evenly from -1 to 1.
const NOISE_POWER: f32 = 1.0 / 3.0;
/// How long a sheet of rain keeps coming on average.
const SHEET_SECONDS: f32 = 1.7;
/// How long a band keeps drifting one way on average.
const DRIFT_SECONDS: f32 = 3.5;

/// One frequency band of a [`DropField`].
#[derive(Clone, Copy)]
pub(crate) struct FieldBand {
    pub(crate) frequency: f32,
    /// Level of the band, in decibels below full scale.
    pub(crate) level: f32,
    /// Share of the band's power that single drops make, from 0 (an even hush) to 1.
    pub(crate) drops: f32,
    /// How long one drop is heard in this band, in seconds.
    pub(crate) ring: f32,
    /// Share of the sound that both ears hear alike, from 0 to 1.
    pub(crate) shared: f32,
}

/// How the drops of a [`DropField`] fall.
#[derive(Clone, Copy)]
pub(crate) struct FieldDrops {
    /// Drops per second that stand out from the hush.
    pub(crate) per_second: f32,
    /// Loudness of the closest drop relative to the most common one.
    pub(crate) nearest: f32,
    /// Seconds a drop takes to rise. Slow rises sound soft, and fast ones crackle.
    pub(crate) rise: f32,
    /// How far each band drifts to either side on its own, in decibels.
    pub(crate) drift: f32,
    /// How far the whole rain swings as it falls in sheets, in decibels.
    pub(crate) sheets: f32,
}

/// The part of the spectrum one drop sounds in.
///
/// What a drop hits and how big it is decide its color, so neighbouring bands of real rain mostly
/// jump at different moments. Drops that reached every band alike would sound like clicks.
struct DropColor {
    center: f32,
    width: f32,
}

impl DropColor {
    /// How far beyond the outer bands a center can lie, in bands.
    const MARGIN: f32 = 0.8;

    fn random(random: &mut Random, bands: usize) -> Self {
        Self::at(random.unit(), bands)
    }

    /// The color at `place`, from 0 (the lowest center) to 1 (the highest).
    fn at(place: f32, bands: usize) -> Self {
        Self {
            center: place * (bands as f32 - 1.0 + 2.0 * Self::MARGIN) - Self::MARGIN,
            // A sharp impact spreads wider than a dull one.
            width: 0.30 + 0.10 * place,
        }
    }

    /// Amplitude the drop has in a band, from 0 to 1.
    fn share(&self, band: usize) -> f32 {
        let distance = (band as f32 - self.center) / self.width;
        (-0.5 * distance * distance).exp()
    }

    /// Mean and mean square of the share that drops give this band.
    fn means(band: usize, bands: usize) -> (f32, f32) {
        const STEPS: usize = 64;
        let mut sums = (0.0, 0.0);
        for step in 0..STEPS {
            let share = Self::at((step as f32 + 0.5) / STEPS as f32, bands).share(band);
            sums.0 += share;
            sums.1 += share * share;
        }
        (sums.0 / STEPS as f32, sums.1 / STEPS as f32)
    }
}

/// Two band-pass filters in a row for every lane.
#[derive(Clone, Copy, Default)]
struct BandFilters {
    /// Input gain and the two feedback factors.
    gain: Lanes,
    turn: Lanes,
    damp: Lanes,
    states: [[Lanes; 2]; 2],
}

impl BandFilters {
    fn new(bands: &[FieldBand]) -> Self {
        let mut filters = Self::default();
        for (lane, band) in bands.iter().enumerate() {
            let (sin, cos) = (TAU * band.frequency / RATE).sin_cos();
            let alpha = sin / (2.0 * BAND_Q);
            let scale = 1.0 / (1.0 + alpha);
            filters.gain.0[lane] = alpha * scale;
            filters.turn.0[lane] = 2.0 * cos * scale;
            filters.damp.0[lane] = (1.0 - alpha) * scale;
        }
        filters
    }

    #[inline(always)]
    fn process(&mut self, mut signal: Lanes) -> Lanes {
        for [first, second] in &mut self.states {
            let input = self.gain * signal;
            signal = input + *first;
            *first = self.turn * signal + *second;
            *second = Lanes::default() - input - self.damp * signal;
        }
        signal
    }
}

/// What both ears share while a stretch of sound is rendered.
struct Tuning {
    /// Level of the steady part of each band at this moment.
    level: Lanes,
    decay: Lanes,
    rise: Lanes,
    shared: Lanes,
    apart: Lanes,
}

/// What one ear hears of the field.
struct Ear {
    noise: NoiseLanes,
    filters: BandFilters,
    /// Loudness of the drops that ring in each band, and the same with their soft rise.
    envelope: Lanes,
    risen: Lanes,
}

impl Ear {
    /// Adds this ear's side of the frames. Each ear has a pass of its own, because the compiler only
    /// finds the vector instructions when the lanes are the innermost work.
    #[inline(never)]
    fn render(
        &mut self,
        channel: usize,
        frames: &mut [Frame],
        tuning: &Tuning,
        common: &mut NoiseLanes,
    ) {
        // Keeps a faded envelope out of the slow denormal range.
        let floor = Lanes::all(1e-18);
        let mut filters = self.filters;
        let mut noise = self.noise;
        let (mut envelope, mut risen) = (self.envelope, self.risen);
        for frame in frames {
            let sound = common.next() * tuning.shared + noise.next() * tuning.apart;
            risen = risen + tuning.rise * (envelope - risen);
            envelope = envelope * tuning.decay + floor;
            frame[channel] += filters.process(sound * (tuning.level + risen)).sum();
        }
        self.filters = filters;
        self.noise = noise;
        self.envelope = envelope;
        self.risen = risen;
    }
}

/// Far drops as filtered noise plus nearer drops as short bursts in a few bands each.
///
/// Plain noise has a steady envelope, which the ear hears as static. Rain does not: its bands jump
/// with each near drop (McDermott and Simoncelli, "Sound texture perception via statistics of the
/// auditory periphery"). The bursts give the bands those sparse peaks, and one decaying envelope
/// per band carries any number of them.
pub(crate) struct DropField {
    random: Random,
    bands: usize,
    drops: FieldDrops,
    arrivals: Arrivals,
    sheet: Wander,
    drifts: Vec<Wander>,
    common: NoiseLanes,
    ears: [Ear; 2],
    hush: Lanes,
    splash: Lanes,
    tuning: Tuning,
}

impl DropField {
    pub(crate) fn new(mut random: Random, bands: &[FieldBand], drops: FieldDrops) -> Self {
        assert!(bands.len() <= LANES, "a field has at most {LANES} bands");
        let mut field = Self {
            bands: bands.len(),
            drops,
            arrivals: Arrivals::new(&mut random, drops.per_second),
            sheet: Wander::new(random.fork(), SHEET_SECONDS),
            drifts: bands
                .iter()
                .map(|_| Wander::new(random.fork(), DRIFT_SECONDS))
                .collect(),
            common: NoiseLanes::new(&mut random),
            ears: std::array::from_fn(|_| Ear {
                noise: NoiseLanes::new(&mut random),
                filters: BandFilters::new(bands),
                envelope: Lanes::default(),
                risen: Lanes::default(),
            }),
            hush: Lanes::default(),
            splash: Lanes::default(),
            tuning: Tuning {
                level: Lanes::default(),
                decay: Lanes::default(),
                rise: Lanes::all(1.0 - decay_per_frame(drops.rise)),
                shared: Lanes::default(),
                apart: Lanes::default(),
            },
            random,
        };
        for (lane, band) in bands.iter().enumerate() {
            // Noise amplitude whose power behind the filters is the level asked for.
            let width = PI * 0.25 * band.frequency / BAND_Q;
            let passed = NOISE_POWER * width / (RATE * 0.5);
            let amplitude = from_decibels(band.level) / passed.sqrt();
            // Mean square of the envelope that drops of unit splash make, from the power law of
            // `distance_loudness`, halved because each drop is shared by two ears.
            let (share, share_power) = DropColor::means(lane, bands.len());
            let ringing = drops.per_second * band.ring;
            let mean = share * ringing * (2.0 - 1.0 / drops.nearest);
            let spread = share_power * ringing * 0.5 * (1.0 + 2.0 * drops.nearest.ln());
            let envelope_power = 0.5 * (mean * mean + spread);
            field.hush.0[lane] = amplitude * (1.0 - band.drops).sqrt();
            field.splash.0[lane] = amplitude * (band.drops / envelope_power).sqrt();
            field.tuning.decay.0[lane] = decay_per_frame(band.ring);
            field.tuning.shared.0[lane] = band.shared.sqrt();
            field.tuning.apart.0[lane] = (1.0 - band.shared).sqrt();
        }
        field
    }

    /// Adds one block to `output`. A stronger rain has louder and more frequent drops, and its
    /// high bands gain more than its low ones. Returns the strength of this moment, so near drops
    /// can follow the same sheets of rain.
    pub(crate) fn render(&mut self, output: &mut Block, strength: f32) -> f32 {
        let strength = strength * from_decibels(self.drops.sheets * self.sheet.advance());
        let last = self.bands.max(2) as f32 - 1.0;
        for (lane, drift) in self.drifts.iter_mut().enumerate() {
            let tilt = 0.7 + 0.6 * lane as f32 / last;
            let drift = from_decibels(self.drops.drift * drift.advance());
            self.tuning.level.0[lane] = self.hush.0[lane] * drift * strength.powf(tilt);
        }
        let per_second = self.drops.per_second * strength;
        let loudness = strength.sqrt();
        let mut start = 0;
        loop {
            let event = self.arrivals.next_in_block(&mut self.random, per_second);
            let end = event.unwrap_or(output.len());
            self.render_span(&mut output[start..end]);
            if event.is_none() {
                break;
            }
            self.land(loudness);
            start = end;
        }
        strength
    }

    fn land(&mut self, strength: f32) {
        let loudness = strength * self.random.distance_loudness(self.drops.nearest);
        let gains = pan_gains(self.random.noise() * 0.92);
        let color = DropColor::random(&mut self.random, self.bands);
        for lane in 0..self.bands {
            let level = self.splash.0[lane] * loudness * color.share(lane);
            for (ear, gain) in self.ears.iter_mut().zip(gains) {
                ear.envelope.0[lane] += level * gain;
            }
        }
    }

    fn render_span(&mut self, frames: &mut [Frame]) {
        let start = self.common;
        for (channel, ear) in self.ears.iter_mut().enumerate() {
            // Both ears hear the same shared noise, so each pass repeats it from the same start.
            self.common = start;
            ear.render(channel, frames, &self.tuning, &mut self.common);
        }
    }
}
