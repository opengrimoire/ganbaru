//! Weather and water that go with rain, or stand on their own.

use crate::Voice;
use crate::drops::{Bubble, Drops, Place};
use crate::dsp::{
    Arrivals, BLOCK_FRAMES, Biquad, Block, Frame, OnePole, RATE, Random, Wander, from_decibels,
    pan_gains, smoothing,
};
use crate::field::{DropField, FieldBand, FieldDrops};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// Levels of the parts of a sound in each ear, which glide to new values over one block.
struct Glide<const PARTS: usize> {
    levels: [Frame; PARTS],
    steps: [Frame; PARTS],
}

impl<const PARTS: usize> Glide<PARTS> {
    fn silent() -> Self {
        Self {
            levels: [[0.0; 2]; PARTS],
            steps: [[0.0; 2]; PARTS],
        }
    }

    /// Reaches `targets` after the next block of frames.
    fn aim(&mut self, targets: [Frame; PARTS]) {
        let ways = self.levels.iter().zip(targets);
        for (step, (level, target)) in self.steps.iter_mut().zip(ways) {
            *step = std::array::from_fn(|ear| (target[ear] - level[ear]) / BLOCK_FRAMES as f32);
        }
    }

    /// The levels of the next frame.
    #[inline]
    fn next(&mut self) -> [Frame; PARTS] {
        for (level, step) in self.levels.iter_mut().zip(&self.steps) {
            level[0] += step[0];
            level[1] += step[1];
        }
        self.levels
    }
}

/// One stretch of a thunder roll.
#[derive(Clone, Copy)]
struct Clap {
    /// Seconds until it is heard.
    delay: f32,
    rise: f32,
    fall: f32,
    level: f32,
    gains: Frame,
}

/// Far thunder: rolls of several claps that arrive one after another and die away slowly.
pub(crate) struct Thunder {
    random: Random,
    next_roll: f32,
    claps: Vec<Clap>,
    age: f32,
    level: Glide<1>,
    /// Brightness of the current roll, from 0 (far) to 1 (closer).
    edge: f32,
    rumble: [[OnePole; 2]; 2],
    edge_filter: [Biquad; 2],
    block_edges: [OnePole; 2],
    flutter: Wander,
}

impl Thunder {
    const MEAN_PAUSE: f32 = 26.0;

    pub(crate) fn new(mut random: Random) -> Self {
        let filters = || [OnePole::low_pass(95.0), OnePole::low_pass(150.0)];
        Self {
            next_roll: random.between(3.0, 9.0),
            claps: Vec::with_capacity(12),
            age: 0.0,
            level: Glide::silent(),
            edge: 0.0,
            rumble: [filters(), filters()],
            edge_filter: [Biquad::band_pass(320.0, 0.6), Biquad::band_pass(320.0, 0.6)],
            block_edges: [OnePole::low_pass(24.0), OnePole::low_pass(24.0)],
            flutter: Wander::new(random.fork(), 0.10),
            random,
        }
    }

    fn start_roll(&mut self) {
        self.claps.clear();
        self.age = 0.0;
        self.edge = self.random.unit().powi(2);
        let strength = self.random.between(0.45, 1.0);
        let center = self.random.noise() * 0.7;
        let count = 4 + (self.random.unit() * 6.0) as usize;
        let mut delay = 0.0;
        for index in 0..count {
            let fade = 1.0 - 0.6 * index as f32 / count as f32;
            self.claps.push(Clap {
                delay,
                rise: self.random.between(0.05, 0.45) * (1.3 - self.edge),
                fall: self.random.between(0.7, 2.6),
                level: strength * fade * self.random.between(0.35, 1.0),
                gains: pan_gains((center + self.random.noise() * 0.5).clamp(-1.0, 1.0) * 0.7),
            });
            delay += self.random.between(0.15, 1.5);
        }
    }

    fn roll_levels(&self) -> Frame {
        let mut levels = [0.0; 2];
        for clap in &self.claps {
            let time = self.age - clap.delay;
            if time <= 0.0 {
                continue;
            }
            let shape = (1.0 - (-time / clap.rise).exp()) * (-time / clap.fall).exp();
            levels[0] += clap.level * shape * clap.gains[0];
            levels[1] += clap.level * shape * clap.gains[1];
        }
        levels
    }
}

impl Voice for Thunder {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.age += BLOCK_SECONDS;
        self.next_roll -= BLOCK_SECONDS * strength;
        if self.next_roll <= 0.0 {
            self.start_roll();
            self.next_roll = 9.0 + self.random.wait(Self::MEAN_PAUSE).min(70.0);
        }
        let flutter = from_decibels(5.0 * self.flutter.advance());
        let target = self.roll_levels().map(|level| level * flutter * strength);
        let [before] = self.level.levels;
        self.level.aim([target]);
        if target.iter().chain(&before).all(|level| *level < 1e-5) {
            self.level = Glide::silent();
            return;
        }
        for frame in block {
            let [level] = self.level.next();
            let common = self.random.noise();
            for channel in 0..2 {
                let noise = 0.8 * common + 0.6 * self.random.noise();
                let [first, second] = &mut self.rumble[channel];
                let low = second.low(first.low(noise)) * 9.0;
                let edge = self.edge_filter[channel].process(noise) * 0.55 * self.edge;
                let sound = self.block_edges[channel].high(low + edge);
                frame[channel] += sound * level[channel];
            }
        }
    }
}

/// Wind: a low body and a moving whisper that follow the same gusts.
pub(crate) struct Wind {
    random: Random,
    gust: Wander,
    swirl: [Wander; 2],
    body: [Biquad; 2],
    whisper: [Biquad; 2],
    rustle: [Biquad; 2],
    levels: Glide<3>,
}

impl Wind {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            gust: Wander::new(random.fork(), 4.5),
            swirl: [
                Wander::new(random.fork(), 1.4),
                Wander::new(random.fork(), 1.4),
            ],
            body: [Biquad::low_pass(210.0, 0.7), Biquad::low_pass(210.0, 0.7)],
            whisper: [Biquad::band_pass(500.0, 1.2), Biquad::band_pass(500.0, 1.2)],
            rustle: [
                Biquad::band_pass(2_600.0, 0.5),
                Biquad::band_pass(2_600.0, 0.5),
            ],
            levels: Glide::silent(),
            random,
        }
    }
}

impl Voice for Wind {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let gust = self.gust.advance();
        let mut targets = [[0.0; 2]; 3];
        for (channel, swirl) in self.swirl.iter_mut().enumerate() {
            let force = gust + 0.45 * swirl.advance();
            let decibels = 7.0 * force;
            targets[0][channel] = from_decibels(decibels * 0.8 + 1.0) * strength;
            targets[1][channel] = from_decibels(decibels * 1.15 - 5.0) * strength;
            // Leaves only join in when it blows harder.
            targets[2][channel] = from_decibels(decibels * 1.6 - 25.0) * strength.powf(1.5);
            self.whisper[channel].tune_band_pass(430.0 * 2.0_f32.powf(force * 0.9), 1.1);
        }
        self.levels.aim(targets);
        for frame in block {
            let levels = self.levels.next();
            let common = self.random.noise();
            for channel in 0..2 {
                let own = self.random.noise();
                let low = self.body[channel].process(0.9 * common + 0.44 * own);
                let middle = self.whisper[channel].process(0.5 * common + 0.87 * own);
                let high = self.rustle[channel].process(own);
                frame[channel] += low * levels[0][channel]
                    + middle * levels[1][channel]
                    + high * levels[2][channel];
            }
        }
    }
}

/// A brook over stones: many bubbles of every size in a thin wash of moving water.
pub(crate) struct Stream {
    random: Random,
    wash: DropField,
    drops: Drops,
    arrivals: Arrivals,
    flow: Wander,
    pools: [(f32, f32, f32); Self::POOLS],
}

impl Stream {
    const POOLS: usize = 5;
    const BUBBLES_PER_SECOND: f32 = 150.0;

    pub(crate) fn new(mut random: Random) -> Self {
        let band = |frequency, level, drops, ring, shared| FieldBand {
            frequency,
            level,
            drops,
            ring,
            shared,
        };
        Self {
            wash: DropField::new(
                random.fork(),
                &[
                    band(150.0, -40.0, 0.10, 0.050, 0.92),
                    band(320.0, -35.0, 0.20, 0.040, 0.75),
                    band(680.0, -35.5, 0.30, 0.026, 0.45),
                    band(1_450.0, -36.5, 0.35, 0.016, 0.18),
                    band(3_000.0, -37.5, 0.35, 0.009, 0.04),
                    band(6_200.0, -41.0, 0.30, 0.005, 0.0),
                    band(12_000.0, -46.0, 0.25, 0.003, 0.0),
                ],
                FieldDrops {
                    per_second: 160.0,
                    nearest: 9.0,
                    rise: 0.002,
                    drift: 4.0,
                    sheets: 4.0,
                },
            ),
            drops: Drops::new(random.fork()),
            arrivals: Arrivals::new(&mut random, Self::BUBBLES_PER_SECOND),
            flow: Wander::new(random.fork(), 0.7),
            // Each pool gurgles around its own pitch and place.
            pools: std::array::from_fn(|index| {
                let place = 2.0 * index as f32 / (Self::POOLS - 1) as f32 - 1.0;
                (
                    place * random.between(0.6, 1.0),
                    random.between_ratio(420.0, 1_500.0),
                    random.between(0.5, 1.0),
                )
            }),
            random,
        }
    }
}

impl Voice for Stream {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.wash.render(block, strength);
        let rate = Self::BUBBLES_PER_SECOND * strength * from_decibels(6.0 * self.flow.advance());
        while let Some(offset) = self.arrivals.next_in_block(&mut self.random, rate) {
            let random = &mut self.random;
            let pool = (random.unit() * Self::POOLS as f32) as usize % Self::POOLS;
            let (position, pitch, level) = self.pools[pool];
            // Bubble sizes follow a power law, and the bigger ones are deeper and louder.
            let size = random.unit().powf(1.6);
            let frequency = (pitch * (3.2 - 2.7 * size)).clamp(260.0, 6_000.0);
            let heard = random.between(0.15, 1.0).powi(3) * (0.25 + 0.75 * size);
            self.drops.bubble(
                offset,
                Place::at(position + random.noise() * 0.2, 0.6),
                Bubble {
                    level: 0.42 * heard * level * strength.sqrt(),
                    frequency,
                    rise: random.between(0.0, 0.16),
                    length: random.between(0.5, 1.0),
                },
            );
        }
        self.drops.render(block);
    }
}

/// One wave on its way up the beach.
struct Swell {
    age: f32,
    /// Seconds from the first murmur to the break, and from the break until it has drawn back.
    build: f32,
    fade: f32,
    level: f32,
    position: f32,
}

/// Ocean waves that build, break, and draw back over the sand, two or three at a time.
pub(crate) struct Waves {
    random: Random,
    next_wave: f32,
    swells: Vec<Swell>,
    roar: [Biquad; 2],
    crash: [Biquad; 2],
    foam: [Biquad; 2],
    levels: Glide<3>,
}

impl Waves {
    pub(crate) fn new(mut random: Random) -> Self {
        let mut waves = Self {
            next_wave: 0.0,
            swells: Vec::with_capacity(4),
            roar: [Biquad::low_pass(230.0, 0.6), Biquad::low_pass(230.0, 0.6)],
            crash: [
                Biquad::band_pass(620.0, 0.40),
                Biquad::band_pass(620.0, 0.40),
            ],
            foam: [
                Biquad::high_pass(2_300.0, 0.6),
                Biquad::high_pass(2_300.0, 0.6),
            ],
            levels: Glide::silent(),
            random: random.fork(),
        };
        // The sea is already moving when the layer starts.
        waves.start_wave();
        waves.swells[0].age = waves.swells[0].build * 0.6;
        waves
    }

    fn start_wave(&mut self) {
        let random = &mut self.random;
        let size = random.between(0.35, 1.0);
        self.swells.push(Swell {
            age: 0.0,
            build: random.between(2.6, 4.6),
            fade: random.between(3.0, 5.5),
            level: size,
            position: random.noise() * 0.6,
        });
        self.next_wave = random.between(4.2, 9.0);
    }
}

impl Voice for Waves {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.next_wave -= BLOCK_SECONDS;
        if self.next_wave <= 0.0 {
            self.start_wave();
        }
        let mut targets = [[0.22, 0.22], [0.13, 0.13], [0.016, 0.016]];
        for swell in &mut self.swells {
            swell.age += BLOCK_SECONDS;
            let since_break = swell.age - swell.build;
            let (roar, crash, foam) = if since_break < 0.0 {
                let near = (swell.age / swell.build).powi(3);
                (near, near * near * 0.5, near.powi(3) * 0.12)
            } else {
                let fade = swell.fade;
                (
                    (-since_break / (fade * 0.38)).exp(),
                    (0.5 + 0.5 * (since_break / 0.25).min(1.0))
                        * (-since_break / (fade * 0.30)).exp(),
                    // Foam hisses on after the crash, as the water runs back.
                    (0.12 + 0.88 * smoothing(since_break, 0.55))
                        * (-since_break / (fade * 0.52)).exp(),
                )
            };
            // A break runs along the beach.
            let run = (swell.position + 0.35 * since_break.clamp(-1.0, 2.0)).clamp(-0.9, 0.9);
            let gains = pan_gains(run * 0.7);
            for channel in 0..2 {
                let level = swell.level * gains[channel];
                targets[0][channel] += 2.0 * roar * level;
                targets[1][channel] += 2.4 * crash * level * swell.level;
                targets[2][channel] += 0.34 * foam * level * swell.level;
            }
        }
        self.swells
            .retain(|swell| swell.age < swell.build + swell.fade * 4.0);
        let tilts = [strength.powf(0.8), strength, strength.powf(1.2)];
        for (target, tilt) in targets.iter_mut().zip(tilts) {
            *target = target.map(|level| level * tilt);
        }
        self.levels.aim(targets);
        for frame in block {
            let levels = self.levels.next();
            let common = self.random.noise();
            for channel in 0..2 {
                let own = self.random.noise();
                frame[channel] += self.roar[channel].process(0.9 * common + 0.44 * own)
                    * 2.2
                    * levels[0][channel]
                    + self.crash[channel].process(0.45 * common + 0.89 * own) * levels[1][channel]
                    + self.foam[channel].process(own) * levels[2][channel];
            }
        }
    }
}
