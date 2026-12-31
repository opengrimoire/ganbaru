//! Small signal-processing parts shared by every generator.

use std::f32::consts::{PI, TAU};

/// Frames per second that every generator renders at.
pub const SAMPLE_RATE: u32 = 48_000;
/// Frames rendered at once; slow modulation advances once per block.
pub const BLOCK_FRAMES: usize = 128;

pub(crate) const RATE: f32 = SAMPLE_RATE as f32;
const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// One stereo sample, left then right.
pub type Frame = [f32; 2];
/// The frames of one render pass.
pub type Block = [Frame; BLOCK_FRAMES];

/// A 64-bit linear congruential generator, whose upper half is random enough for sound.
#[derive(Clone)]
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        let mut random = Self(seed ^ 0x9e37_79b9_7f4a_7c15);
        // Seeds that differ in few bits start apart after the first steps.
        for _ in 0..4 {
            random.bits();
        }
        random
    }

    /// A generator with its own sequence, derived from this one.
    pub(crate) fn fork(&mut self) -> Self {
        let high = u64::from(self.bits()) << 32;
        Self::new(high | u64::from(self.bits()))
    }

    /// 32 random bits.
    pub(crate) fn bits(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    /// White noise from -1 to 1.
    #[inline]
    pub(crate) fn noise(&mut self) -> f32 {
        self.bits() as i32 as f32 * (1.0 / 2_147_483_648.0)
    }

    /// A value above 0 and up to 1.
    pub(crate) fn unit(&mut self) -> f32 {
        ((self.bits() >> 8) as f32 + 1.0) * (1.0 / 16_777_216.0)
    }

    pub(crate) fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// A value between two positive limits, spread evenly over their ratio, as pitch is heard.
    pub(crate) fn between_ratio(&mut self, low: f32, high: f32) -> f32 {
        low * (high / low).powf(self.unit())
    }

    pub(crate) fn chance(&mut self, probability: f32) -> bool {
        self.unit() <= probability
    }

    /// Time to the next event of a random process with this mean interval.
    pub(crate) fn wait(&mut self, mean: f32) -> f32 {
        -self.unit().ln() * mean
    }

    /// Loudness of a drop that lands anywhere on the ground around the listener.
    ///
    /// Area grows with the square of distance and sound pressure falls with distance, so the
    /// result follows a power law: most drops are faint and few are close. `nearest` is the
    /// loudness of the closest drop allowed.
    pub(crate) fn distance_loudness(&mut self, nearest: f32) -> f32 {
        (1.0 / self.unit().sqrt()).min(nearest)
    }
}

/// Share of the remaining way a smoother covers in each step of `step` seconds.
pub(crate) fn smoothing(step: f32, time_constant: f32) -> f32 {
    1.0 - (-step / time_constant).exp()
}

/// Factor that decays a value by `1/e` in `seconds` when applied once per frame.
pub(crate) fn decay_per_frame(seconds: f32) -> f32 {
    (-1.0 / (seconds * RATE)).exp()
}

pub(crate) fn from_decibels(decibels: f32) -> f32 {
    10.0_f32.powf(decibels / 20.0)
}

/// A single-pole low-pass filter.
#[derive(Clone, Default)]
pub(crate) struct OnePole {
    share: f32,
    value: f32,
}

impl OnePole {
    pub(crate) fn low_pass(frequency: f32) -> Self {
        let mut filter = Self::default();
        filter.tune(frequency);
        filter
    }

    /// Moves the edge without a jump in the sound.
    pub(crate) fn tune(&mut self, frequency: f32) {
        self.share = 1.0 - (-TAU * frequency / RATE).exp();
    }

    #[inline]
    pub(crate) fn low(&mut self, input: f32) -> f32 {
        self.value += self.share * (input - self.value);
        self.value
    }

    /// What the low-pass takes away.
    #[inline]
    pub(crate) fn high(&mut self, input: f32) -> f32 {
        input - self.low(input)
    }
}

/// A two-pole filter in transposed direct form.
#[derive(Clone, Default)]
pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    /// Passes a band with unity gain at its center.
    pub(crate) fn band_pass(frequency: f32, q: f32) -> Self {
        let mut filter = Self::default();
        filter.tune_band_pass(frequency, q);
        filter
    }

    /// Moves a band-pass without clearing what it is ringing with.
    pub(crate) fn tune_band_pass(&mut self, frequency: f32, q: f32) {
        let (sin, cos) = (TAU * frequency / RATE).sin_cos();
        let alpha = sin / (2.0 * q);
        let scale = 1.0 / (1.0 + alpha);
        self.b = [alpha * scale, 0.0, -alpha * scale];
        self.a = [-2.0 * cos * scale, (1.0 - alpha) * scale];
    }

    pub(crate) fn low_pass(frequency: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * frequency / RATE).sin_cos();
        let alpha = sin / (2.0 * q);
        let scale = 1.0 / (1.0 + alpha);
        let edge = (1.0 - cos) * 0.5 * scale;
        Self {
            b: [edge, 2.0 * edge, edge],
            a: [-2.0 * cos * scale, (1.0 - alpha) * scale],
            z: [0.0; 2],
        }
    }

    pub(crate) fn high_pass(frequency: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * frequency / RATE).sin_cos();
        let alpha = sin / (2.0 * q);
        let scale = 1.0 / (1.0 + alpha);
        let edge = (1.0 + cos) * 0.5 * scale;
        Self {
            b: [edge, -2.0 * edge, edge],
            a: [-2.0 * cos * scale, (1.0 - alpha) * scale],
            z: [0.0; 2],
        }
    }

    #[inline]
    pub(crate) fn process(&mut self, input: f32) -> f32 {
        let output = self.b[0] * input + self.z[0];
        self.z[0] = self.b[1] * input - self.a[0] * output + self.z[1];
        self.z[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}

/// A value from -1 to 1 that wanders smoothly and never repeats.
///
/// It heads for a random target, picks another after a random time, and passes through two
/// smoothers, so neither its value nor its direction jumps.
#[derive(Clone)]
pub(crate) struct Wander {
    random: Random,
    mean_hold: f32,
    remaining: f32,
    target: f32,
    share: f32,
    smoothed: [f32; 2],
}

impl Wander {
    /// `mean_hold` is the average number of seconds it keeps one direction.
    pub(crate) fn new(mut random: Random, mean_hold: f32) -> Self {
        let start = random.noise();
        Self {
            random,
            mean_hold,
            remaining: 0.0,
            target: start,
            share: smoothing(BLOCK_SECONDS, mean_hold * 0.35),
            smoothed: [start; 2],
        }
    }

    /// Advances by one block.
    pub(crate) fn advance(&mut self) -> f32 {
        self.remaining -= BLOCK_SECONDS;
        if self.remaining <= 0.0 {
            self.target = self.random.noise();
            self.remaining = self.mean_hold * self.random.between(0.4, 1.6);
        }
        self.smoothed[0] += self.share * (self.target - self.smoothed[0]);
        self.smoothed[1] += self.share * (self.smoothed[0] - self.smoothed[1]);
        self.smoothed[1]
    }
}

/// Random events that happen independently of each other, like drops landing.
pub(crate) struct Arrivals {
    /// Frames until the next event, relative to the start of the current block.
    next: f32,
}

impl Arrivals {
    pub(crate) fn new(random: &mut Random, per_second: f32) -> Self {
        Self {
            next: random.wait(RATE / per_second),
        }
    }

    /// The frame of the next event in this block, or `None` once the block has no more.
    pub(crate) fn next_in_block(&mut self, random: &mut Random, per_second: f32) -> Option<usize> {
        if self.next >= BLOCK_FRAMES as f32 {
            self.next -= BLOCK_FRAMES as f32;
            return None;
        }
        let frame = self.next as usize;
        self.next += random.wait(RATE / per_second.max(0.001));
        Some(frame)
    }
}

/// Moves a phase given in turns, from 0 to 1, on by a positive `step`.
#[inline]
pub(crate) fn turned(turns: f32, step: f32) -> f32 {
    let turns = turns + step;
    turns - (turns as i32) as f32
}

/// The sine of a phase given in turns, from 0 to 1. Its overtones stay below -70 dB.
#[inline]
pub(crate) fn sine(turns: f32) -> f32 {
    // Folds the phase onto the quarter turns around zero, where a short series is exact enough.
    let turns = if turns > 0.5 { turns - 1.0 } else { turns };
    let folded = if turns.abs() > 0.25 {
        0.5_f32.copysign(turns) - turns
    } else {
        turns
    };
    let square = folded * folded;
    folded * (TAU + square * (-41.341_7 + square * (81.605_2 - 76.705_9 * square)))
}

/// Equal-power gains for a position from -1 (left) to 1 (right).
pub(crate) fn pan_gains(position: f32) -> Frame {
    let angle = (position + 1.0) * (PI / 4.0);
    [angle.cos(), angle.sin()]
}

/// Leaves quiet sound alone and bends peaks so they stay below full scale.
#[inline]
pub(crate) fn soften_peak(sample: f32) -> f32 {
    const KNEE: f32 = 0.6;
    let magnitude = sample.abs();
    if magnitude <= KNEE {
        return sample;
    }
    let over = (magnitude - KNEE) / (1.0 - KNEE);
    (KNEE + (1.0 - KNEE) * (over / (1.0 + over))).copysign(sample)
}
