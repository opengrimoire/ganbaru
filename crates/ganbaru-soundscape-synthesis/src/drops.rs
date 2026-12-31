//! Single drops close enough to be heard one by one.

use std::f32::consts::TAU;

use crate::dsp::{Block, Frame, OnePole, RATE, Random, decay_per_frame, pan_gains};

/// Longest sound one drop can make, plus the block it starts in. A power of two.
const RING_FRAMES: usize = 16_384;
const RING_MASK: usize = RING_FRAMES - 1;
/// Widest delay between the ears, about the width of a head at the speed of sound.
const EAR_DELAY_FRAMES: f32 = 30.0;
/// Decay times after which a sound is inaudible (-60 dB).
const TAIL_DECAYS: f32 = 6.9;
/// Too small to hear, but enough to keep a fading value out of the slow denormal range.
const DENORMAL_GUARD: f32 = 1e-18;

/// Where a drop lands, as each ear hears it.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    gains: Frame,
    delays: [usize; 2],
    /// Cutoff of the high frequencies that distance takes away.
    brightness: f32,
}

impl Place {
    /// A place anywhere around the listener. `spread` is how wide the scene is, from 0 to 1, and
    /// `closeness` how near the drop is, from 0 to 1.
    pub(crate) fn random(random: &mut Random, spread: f32, closeness: f32) -> Self {
        Self::at(random.noise() * spread, closeness)
    }

    /// A place at `position`, from -1 (left) to 1 (right).
    pub(crate) fn at(position: f32, closeness: f32) -> Self {
        let position = position.clamp(-1.0, 1.0);
        let gains = pan_gains(position * 0.8);
        let lag = position * EAR_DELAY_FRAMES;
        Self {
            gains,
            delays: [lag.max(0.0) as usize, (-lag).max(0.0) as usize],
            brightness: 2_500.0 + 11_500.0 * closeness.clamp(0.0, 1.0),
        }
    }
}

/// A damped resonance of the surface a drop hits.
#[derive(Clone, Copy)]
pub(crate) struct Tone {
    pub(crate) frequency: f32,
    /// Seconds until it falls by `1/e`.
    pub(crate) decay: f32,
    pub(crate) level: f32,
}

/// The burst of a drop that breaks on a surface.
#[derive(Clone, Copy)]
pub(crate) struct Impact {
    pub(crate) level: f32,
    /// Seconds the burst takes to rise; soft surfaces rise slowly.
    pub(crate) attack: f32,
    /// Seconds until the noisy part falls by `1/e`.
    pub(crate) decay: f32,
    /// Lower and upper edge of the noisy part.
    pub(crate) body: f32,
    pub(crate) top: f32,
}

/// An air bubble that a drop traps under water.
#[derive(Clone, Copy)]
pub(crate) struct Bubble {
    pub(crate) level: f32,
    pub(crate) frequency: f32,
    /// Pitch rise over its damping, near 0.1 for drops.
    pub(crate) rise: f32,
    /// Multiplies the physical ring time.
    pub(crate) length: f32,
}

/// Overlapping drop sounds. Each one is written ahead when it lands, so no voice has to be kept.
pub(crate) struct Drops {
    ring: Box<[Frame]>,
    cursor: usize,
    random: Random,
}

impl Drops {
    pub(crate) fn new(random: Random) -> Self {
        Self {
            ring: vec![[0.0; 2]; RING_FRAMES].into_boxed_slice(),
            cursor: 0,
            random,
        }
    }

    /// Adds the block that is due to `output` and clears it for reuse.
    pub(crate) fn render(&mut self, output: &mut Block) {
        for frame in output {
            let due = &mut self.ring[self.cursor];
            frame[0] += due[0];
            frame[1] += due[1];
            *due = [0.0; 2];
            self.cursor = (self.cursor + 1) & RING_MASK;
        }
    }

    /// Frames a sound that starts at `offset` may take before it runs into the block that is due.
    fn limit(offset: usize, frames: f32) -> usize {
        let room = RING_FRAMES - EAR_DELAY_FRAMES as usize - 1;
        (frames as usize).min(room.saturating_sub(offset))
    }

    /// Adds an impact that starts `offset` frames into the block rendered next.
    pub(crate) fn impact(&mut self, offset: usize, place: Place, impact: Impact, tones: &[Tone]) {
        let audible =
            |decay: f32| Self::limit(offset, (decay * TAIL_DECAYS + impact.attack) * RATE);
        let burst = audible(impact.decay);
        let frames = tones
            .iter()
            .map(|tone| audible(tone.decay))
            .fold(burst, usize::max);
        let rise = decay_per_frame(impact.attack);
        let fall = decay_per_frame(impact.decay);
        let mut body = OnePole::low_pass(impact.body);
        let mut top = [OnePole::low_pass(impact.top), OnePole::low_pass(impact.top)];
        let mut far = OnePole::low_pass(place.brightness);
        let mut closed = 1.0;
        let mut envelope = impact.level;
        let mut voices = [Resonance::default(); 4];
        for (voice, tone) in voices.iter_mut().zip(tones) {
            *voice = Resonance::new(*tone, impact.level, self.random.unit());
        }
        let voices = &mut voices[..tones.len().min(4)];
        for index in 0..frames {
            let mut sample = 0.0;
            if index < burst {
                let [first, second] = &mut top;
                sample = second.low(first.low(body.high(self.random.noise()))) * envelope;
                envelope *= fall;
            }
            for voice in &mut *voices {
                sample += voice.next();
            }
            closed = closed * rise + DENORMAL_GUARD;
            self.add(offset + index, place, far.low(sample * (1.0 - closed)));
        }
    }

    /// Adds a bubble that starts `offset` frames into the block rendered next.
    ///
    /// The damping follows the physics of a sounding bubble (van den Doel, "Physically-based
    /// models for liquid sounds"): `0.043 f + 0.0014 f^1.5` per second.
    pub(crate) fn bubble(&mut self, offset: usize, place: Place, bubble: Bubble) {
        let frequency = bubble.frequency;
        let damping = (0.043 * frequency + 0.0014 * frequency.powf(1.5)) / bubble.length;
        let frames = Self::limit(offset, TAIL_DECAYS / damping * RATE);
        let fall = decay_per_frame(1.0 / damping);
        // A bubble closes within about one cycle, which is what keeps it from clicking.
        let rise = decay_per_frame(0.6 / frequency);
        let mut step = TAU * frequency / RATE;
        let growth = step * bubble.rise * damping / RATE;
        let mut phase = 0.0_f32;
        let mut envelope = bubble.level;
        let mut closed = 1.0;
        for index in 0..frames {
            closed = closed * rise + DENORMAL_GUARD;
            self.add(
                offset + index,
                place,
                phase.sin() * envelope * (1.0 - closed),
            );
            envelope *= fall;
            step += growth;
            phase += step;
            if phase > TAU {
                phase -= TAU;
            }
        }
    }

    #[inline]
    fn add(&mut self, offset: usize, place: Place, sample: f32) {
        for channel in 0..2 {
            let index = (self.cursor + offset + place.delays[channel]) & RING_MASK;
            self.ring[index][channel] += sample * place.gains[channel];
        }
    }
}

/// A decaying sine computed from its two previous values.
#[derive(Clone, Copy, Default)]
struct Resonance {
    first: f32,
    second: f32,
    turn: f32,
    damp: f32,
}

impl Resonance {
    fn new(tone: Tone, level: f32, phase: f32) -> Self {
        let radius = decay_per_frame(tone.decay);
        let step = TAU * tone.frequency / RATE;
        let phase = phase * TAU;
        let level = level * tone.level;
        Self {
            first: level * phase.sin(),
            second: level * (phase - step).sin() / radius,
            turn: 2.0 * radius * step.cos(),
            damp: radius * radius,
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        let value = self.first;
        self.first = self.turn * value - self.damp * self.second;
        self.second = value;
        value
    }
}
