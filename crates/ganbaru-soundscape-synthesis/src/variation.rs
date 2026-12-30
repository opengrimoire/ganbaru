//! Natural level changes for any layer: a slow drift, with a brief swell or lull now and then.

use crate::dsp::{Random, from_decibels};

/// Loudest a layer rises above its own level at full variation, in decibels.
pub const HIGHEST_DECIBELS: f32 = 6.0;
/// Quietest a layer falls below its own level at full variation, in decibels.
pub const LOWEST_DECIBELS: f32 = -16.0;

const DRIFT_DECIBELS: f32 = 6.5;
const DRIFT_HOLD_SECONDS: f32 = 6.0;
const MEAN_PAUSE_SECONDS: f32 = 9.0;
const SHORTEST_PAUSE_SECONDS: f32 = 2.5;
const SWELL_CHANCE: f32 = 0.6;

/// A brief departure from the usual level that rises and falls smoothly.
struct Surge {
    age: f32,
    length: f32,
    /// Share of the length spent on the way to the peak.
    peak: f32,
    decibels: f32,
}

impl Surge {
    fn level(&self) -> f32 {
        let place = self.age / self.length;
        let side = if place < self.peak {
            place / self.peak
        } else {
            (1.0 - place) / (1.0 - self.peak)
        };
        let side = side.clamp(0.0, 1.0);
        self.decibels * side * side * (3.0 - 2.0 * side)
    }
}

/// Random level changes of one layer. Every layer of a mix has its own, so they never move together.
pub struct Variation {
    random: Random,
    drift_target: f32,
    drift_remaining: f32,
    drift: [f32; 2],
    pause: f32,
    surge: Option<Surge>,
}

impl Variation {
    pub fn new(seed: u64) -> Self {
        let mut random = Random::new(seed ^ 0x5bd1_e995_7f4a_7c15);
        Self {
            drift_target: 0.0,
            drift_remaining: 0.0,
            drift: [0.0; 2],
            pause: random.between(1.0, MEAN_PAUSE_SECONDS),
            surge: None,
            random,
        }
    }

    /// Advances by `seconds` and returns the level change in decibels for an `amount` from 0 to 1.
    pub fn advance(&mut self, seconds: f32, amount: f32) -> f32 {
        self.drift_remaining -= seconds;
        if self.drift_remaining <= 0.0 {
            self.drift_target = self.random.noise();
            self.drift_remaining = DRIFT_HOLD_SECONDS * self.random.between(0.4, 1.6);
        }
        let share = (seconds / (DRIFT_HOLD_SECONDS * 0.3)).min(1.0);
        self.drift[0] += share * (self.drift_target - self.drift[0]);
        self.drift[1] += share * (self.drift[0] - self.drift[1]);
        let surge = self.advance_surge(seconds);
        let decibels = self.drift[1] * DRIFT_DECIBELS + surge;
        amount.clamp(0.0, 1.0) * decibels.clamp(LOWEST_DECIBELS, HIGHEST_DECIBELS)
    }

    fn advance_surge(&mut self, seconds: f32) -> f32 {
        if let Some(surge) = &mut self.surge {
            surge.age += seconds;
            if surge.age < surge.length {
                return surge.level();
            }
            self.surge = None;
            self.pause = SHORTEST_PAUSE_SECONDS
                + self
                    .random
                    .wait(MEAN_PAUSE_SECONDS - SHORTEST_PAUSE_SECONDS)
                    .min(MEAN_PAUSE_SECONDS * 4.0);
            return 0.0;
        }
        self.pause -= seconds;
        if self.pause <= 0.0 {
            let swell = self.random.chance(SWELL_CHANCE);
            self.surge = Some(Surge {
                age: 0.0,
                length: self.random.between(2.0, 7.0),
                // Gusts come up faster than they die away.
                peak: self.random.between(0.25, 0.5),
                decibels: if swell {
                    self.random.between(3.0, 8.0)
                } else {
                    -self.random.between(4.0, 12.0)
                },
            });
        }
        0.0
    }
}

/// Amplitude that a level change in decibels stands for.
pub fn gain(decibels: f32) -> f32 {
    from_decibels(decibels)
}
