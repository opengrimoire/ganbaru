//! A window pane, computed from its size and weight instead of recorded.

use std::f32::consts::{PI, TAU};

use crate::dsp::{RATE, Random};

const WIDTH_METERS: f32 = 1.1;
const HEIGHT_METERS: f32 = 0.8;
const THICKNESS_METERS: f32 = 0.004;
/// Speed of long waves in glass, in meters per second.
const WAVE_SPEED: f32 = 5_400.0;
/// Share of its energy that a mounted pane loses to its frame and the air, per radian.
const LOSS: f32 = 0.035;
/// Loss per second of the lowest modes, which the soft seal of the frame takes.
const SEAL_LOSS: f32 = 34.0;
/// Glass radiates poorly below the frequency at which its waves outrun sound in air.
const COINCIDENCE_HERTZ: f32 = 3_000.0;
/// The band in which a drop can move the pane enough to be heard.
const LOWEST_HERTZ: f32 = 85.0;
const HIGHEST_HERTZ: f32 = 7_500.0;
/// Decay times after which a mode is inaudible (-60 dB).
const TAIL_DECAYS: f32 = 6.9;
/// Places on the pane whose answer is kept.
const SPOTS: usize = 12;
const ANSWER_FRAMES: usize = 3_072;

/// How a mounted pane of glass answers a blow, at several places on it.
///
/// A plate has hundreds of modes, and each place excites its own share of them. That makes every
/// drop sound different and still like the same window, where a few tuned notes sound like a toy.
pub(crate) struct Pane {
    spots: Vec<Box<[f32]>>,
}

impl Pane {
    pub(crate) fn new(random: &mut Random) -> Self {
        let spots = (0..SPOTS)
            .map(|_| Self::answer(random.between(0.06, 0.94), random.between(0.06, 0.94)))
            .collect();
        Self { spots }
    }

    /// The sound of a blow at a place given as shares of the width and height.
    ///
    /// The modes are those of a thin plate that is held at its edges but can turn there.
    fn answer(across: f32, up: f32) -> Box<[f32]> {
        let stiffness = PI / 12.0_f32.sqrt() / 2.0 * WAVE_SPEED * THICKNESS_METERS;
        let mut answer = vec![0.0; ANSWER_FRAMES].into_boxed_slice();
        for column in 1.. {
            let wide = (column as f32 / WIDTH_METERS).powi(2);
            if stiffness * wide > HIGHEST_HERTZ {
                break;
            }
            for row in 1.. {
                let frequency = stiffness * (wide + (row as f32 / HEIGHT_METERS).powi(2));
                if frequency > HIGHEST_HERTZ {
                    break;
                }
                if frequency < LOWEST_HERTZ {
                    continue;
                }
                // Halves of the pane that move against each other cancel out in the air.
                let moved_air = if column % 2 == 1 && row % 2 == 1 {
                    1.0
                } else {
                    0.5
                };
                let reach = (frequency / COINCIDENCE_HERTZ).min(1.0).sqrt();
                let level = (column as f32 * PI * across).sin()
                    * (row as f32 * PI * up).sin()
                    * moved_air
                    * reach;
                let loss = SEAL_LOSS + PI * LOSS * frequency;
                Self::add_mode(&mut answer, frequency, level, loss);
            }
        }
        let power = answer.iter().map(|sample| sample * sample).sum::<f32>();
        let scale = 1.0 / power.max(f32::MIN_POSITIVE).sqrt();
        answer.iter_mut().for_each(|sample| *sample *= scale);
        answer
    }

    fn add_mode(answer: &mut [f32], frequency: f32, level: f32, loss: f32) {
        let step = TAU * frequency / RATE;
        let radius = (-loss / RATE).exp();
        let (turn, damp) = (2.0 * radius * step.cos(), radius * radius);
        let (mut now, mut before) = (level, level * step.cos() / radius);
        let audible = (TAIL_DECAYS / loss * RATE) as usize;
        for sample in answer.iter_mut().take(audible) {
            *sample += now;
            (now, before) = (turn * now - damp * before, now);
        }
    }

    /// The answer of a random place, of unit energy. Two kept places are mixed, so that hardly any
    /// two drops sound the same.
    pub(crate) fn struck(
        &self,
        random: &mut Random,
        level: f32,
    ) -> impl ExactSizeIterator<Item = f32> + use<'_> {
        let first = random.bits() as usize % SPOTS;
        let second = (first + 1 + random.bits() as usize % (SPOTS - 1)) % SPOTS;
        let share = random.noise() * 0.8;
        let level = level / (1.0 + share * share).sqrt();
        self.spots[first]
            .iter()
            .zip(&self.spots[second])
            .map(move |(one, other)| (one + share * other) * level)
    }
}
