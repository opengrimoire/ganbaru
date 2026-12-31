//! A wood fire a few steps away.
//!
//! Its shape follows field recordings of fireplaces and of a small campfire. Most of the sound is
//! the flame: a low, fluttering breath with little above 500 Hz. The crackle that people remember is
//! sparse: one or two clear snaps a second, each over within a few milliseconds, with fainter ticks
//! in clusters and long quiet moments between. An even crackle is what frying sounds like.

use crate::Voice;
use crate::drops::{Burst, Drops, Place};
use crate::dsp::{
    Arrivals, BLOCK_FRAMES, Biquad, Block, OnePole, RATE, Random, Wander, from_decibels,
};
use crate::room::Room;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// The burning gas: a low breath that flutters, and a thin hiss above it.
struct Flame {
    random: Random,
    body: [[Biquad; 2]; 2],
    hiss: [[OnePole; 2]; 2],
    flutter: [Wander; 2],
    swell: Wander,
    draft: Wander,
    level: f32,
    hiss_level: f32,
}

impl Flame {
    fn new(mut random: Random) -> Self {
        Self {
            body: std::array::from_fn(|_| {
                [Biquad::high_pass(48.0, 0.7), Biquad::low_pass(190.0, 0.6)]
            }),
            hiss: std::array::from_fn(|_| [OnePole::low_pass(1_800.0), OnePole::low_pass(6_500.0)]),
            flutter: [
                Wander::new(random.fork(), 0.032),
                Wander::new(random.fork(), 0.17),
            ],
            swell: Wander::new(random.fork(), 3.4),
            draft: Wander::new(random.fork(), 1.3),
            random,
            level: 0.0,
            hiss_level: 0.0,
        }
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        let swell = from_decibels(2.8 * self.swell.advance());
        let [fast, slow] = &mut self.flutter;
        let flap = from_decibels(6.5 * fast.advance() + 2.0 * slow.advance());
        let target = strength * swell * flap;
        let step = (target - self.level) / BLOCK_FRAMES as f32;
        let hiss = strength * swell.sqrt() * from_decibels(4.0 * self.draft.advance());
        let hiss_step = (hiss - self.hiss_level) / BLOCK_FRAMES as f32;
        for frame in block {
            self.level += step;
            self.hiss_level += hiss_step;
            // The flame is one body, so both ears hear nearly the same breath.
            let shared = self.random.noise();
            for (ear, sample) in frame.iter_mut().enumerate() {
                let own = self.random.noise();
                let [low, high] = &mut self.body[ear];
                let breath = high.process(low.process(shared + 0.35 * own));
                let [floor, ceiling] = &mut self.hiss[ear];
                let hiss = ceiling.low(floor.high(own));
                *sample += 0.72 * breath * self.level + 0.014 * hiss * self.hiss_level;
            }
        }
    }
}

/// Wood that splits: ticks that come in clusters, and now and then a log that pops.
struct Crackle {
    random: Random,
    drops: Drops,
    ticks: Arrivals,
    pops: Arrivals,
    activity: Wander,
    /// Seconds of extra ticks that a pop leaves behind.
    embers: f32,
}

impl Crackle {
    const TICKS_PER_SECOND: f32 = 3.2;
    /// Ticks a second while the splinters of a pop fall.
    const EMBERS_PER_SECOND: f32 = 26.0;
    /// Ticks are drawn at this rate, and only the share that is due is heard. The rate can then rise
    /// at once, without waiting for a tick drawn in a quiet moment.
    const MOST_TICKS_PER_SECOND: f32 = 60.0;
    const POPS_PER_SECOND: f32 = 0.22;

    fn new(mut random: Random) -> Self {
        Self {
            drops: Drops::new(random.fork()),
            ticks: Arrivals::new(&mut random, Self::MOST_TICKS_PER_SECOND),
            pops: Arrivals::new(&mut random, Self::POPS_PER_SECOND),
            activity: Wander::new(random.fork(), 2.2),
            embers: 0.0,
            random,
        }
    }

    /// Splits stay within the hearth, a little to either side.
    fn place(random: &mut Random, closeness: f32) -> Place {
        Place::random(random, 0.55, closeness)
    }

    fn tick(&mut self, offset: usize, loudness: f32) {
        let random = &mut self.random;
        let heard = random.distance_loudness(9.0);
        let place = Self::place(random, 0.25 + 0.05 * heard);
        let level = 0.19 * heard * loudness;
        // Thin splinters snap higher and shorter than thick ones.
        let size = random.unit();
        self.drops.impact(
            offset,
            place,
            0.000_35,
            [
                Burst {
                    body: 900.0 + 1_900.0 * (1.0 - size),
                    top: 3_200.0 + 4_500.0 * (1.0 - size),
                    level: level * 1.6,
                    decay: random.between(0.000_7, 0.001_9),
                },
                Burst {
                    body: 350.0,
                    top: 1_300.0,
                    level: level * 1.1 * size,
                    decay: random.between(0.002, 0.005),
                },
            ],
        );
    }

    fn pop(&mut self, offset: usize, loudness: f32) {
        let random = &mut self.random;
        let level = 0.42 * random.between_ratio(0.45, 1.3) * loudness;
        let place = Self::place(random, 0.55);
        self.drops.impact(
            offset,
            place,
            0.000_6,
            [
                Burst {
                    body: 180.0,
                    top: 800.0,
                    level: level * 2.6,
                    decay: random.between(0.006, 0.013),
                },
                Burst {
                    body: 900.0,
                    top: 4_200.0,
                    level: level * 1.5,
                    decay: random.between(0.002, 0.004),
                },
            ],
        );
        self.embers = random.between(0.15, 0.7);
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        let loudness = strength.sqrt();
        let mut rate =
            Self::TICKS_PER_SECOND * strength * from_decibels(17.0 * self.activity.advance());
        if self.embers > 0.0 {
            rate += Self::EMBERS_PER_SECOND;
            self.embers -= BLOCK_SECONDS;
        }
        while let Some(offset) = self
            .ticks
            .next_in_block(&mut self.random, Self::MOST_TICKS_PER_SECOND)
        {
            if self.random.chance(rate / Self::MOST_TICKS_PER_SECOND) {
                self.tick(offset, loudness);
            }
        }
        let pops = Self::POPS_PER_SECOND * strength;
        while let Some(offset) = self.pops.next_in_block(&mut self.random, pops) {
            self.pop(offset, loudness);
        }
        self.drops.render(block);
    }
}

/// A wood fire: the breath of the flames, and the wood that ticks and pops in them.
pub(crate) struct Fire {
    flame: Flame,
    crackle: Crackle,
    hearth: Room,
}

impl Fire {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            flame: Flame::new(random.fork()),
            crackle: Crackle::new(random.fork()),
            hearth: Room::new(0.32, 2_600.0, 0.22),
        }
    }
}

impl Voice for Fire {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.crackle.render(block, strength);
        self.hearth.process(block);
        self.flame.render(block, strength);
    }
}
