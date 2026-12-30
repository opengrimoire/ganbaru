//! Plain noise, the same in both ears.

use crate::Voice;
use crate::dsp::{Block, RATE, Random};

/// Peak level of plain noise.
pub(crate) const NOISE_AMPLITUDE: f32 = 0.22;
const PINK_ROWS: usize = 7;
/// Rise from silence that keeps the first frames from clicking.
const RAMP_FRAMES: f32 = 0.04 * RATE;

/// How the energy of plain noise is spread over pitch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NoiseColor {
    White,
    Pink,
    Brown,
}

pub(crate) struct Noise {
    color: NoiseColor,
    random: Random,
    ramp: f32,
    pink_rows: [f32; PINK_ROWS],
    pink_counter: u32,
    brown_value: f32,
    brown_mean: f32,
}

impl Noise {
    pub(crate) fn new(color: NoiseColor, random: Random) -> Self {
        Self {
            color,
            random,
            ramp: 0.0,
            pink_rows: [0.0; PINK_ROWS],
            pink_counter: 0,
            brown_value: 0.0,
            brown_mean: 0.0,
        }
    }

    fn next(&mut self) -> f32 {
        let white = self.random.noise();
        let shaped = match self.color {
            NoiseColor::White => white,
            NoiseColor::Pink => {
                self.pink_counter = self.pink_counter.wrapping_add(1);
                let row = self.pink_counter.trailing_zeros() as usize;
                self.pink_rows[row.min(PINK_ROWS - 1)] = white;
                (self.pink_rows.iter().sum::<f32>() + white) / (PINK_ROWS + 1) as f32
            }
            NoiseColor::Brown => {
                self.brown_value = (self.brown_value * 0.995 + white * 0.055).clamp(-1.0, 1.0);
                self.brown_mean = self.brown_mean * 0.9995 + self.brown_value * 0.0005;
                (self.brown_value - self.brown_mean) * 0.8
            }
        };
        self.ramp = (self.ramp + 1.0 / RAMP_FRAMES).min(1.0);
        (shaped * NOISE_AMPLITUDE * self.ramp).clamp(-NOISE_AMPLITUDE, NOISE_AMPLITUDE)
    }
}

impl Voice for Noise {
    fn render(&mut self, block: &mut Block, strength: f32) {
        for frame in block {
            let sample = self.next() * strength;
            frame[0] += sample;
            frame[1] += sample;
        }
    }
}
