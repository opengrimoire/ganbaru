//! What readers and writers sound like in a quiet room.

use crate::Voice;
use crate::drops::{Burst, Drops, Place};
use crate::dsp::{
    Arrivals, BLOCK_FRAMES, Biquad, Block, OnePole, RATE, Random, Wander, from_decibels, smoothing,
};
use crate::rests::Rest;
use crate::space::{Space, Spot};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// A moment in the turning of a page, reached at a share of its whole length.
#[derive(Clone, Copy)]
struct Moment {
    at: f32,
    /// How much the paper creaks and rubs.
    rustle: f32,
    /// How much air the page moves.
    air: f32,
    /// Center of the sound of the moving air, in hertz.
    pitch: f32,
}

const fn moment(at: f32, rustle: f32, air: f32, pitch: f32) -> Moment {
    Moment {
        at,
        rustle,
        air,
        pitch,
    }
}

/// A finger slides under the corner, the sheet bends and swings over, falls, and is smoothed down.
const TURN: [Moment; 9] = [
    moment(0.0, 0.0, 0.0, 2_600.0),
    moment(0.12, 0.24, 0.20, 3_000.0),
    moment(0.24, 0.12, 0.10, 2_400.0),
    moment(0.36, 1.0, 0.55, 1_900.0),
    moment(0.50, 0.55, 1.0, 2_900.0),
    moment(0.64, 0.30, 0.60, 1_700.0),
    moment(0.74, 0.60, 0.40, 1_200.0),
    moment(0.86, 0.10, 0.26, 2_200.0),
    moment(1.0, 0.0, 0.0, 2_600.0),
];
/// When the sheet touches the page under it.
const LANDING: f32 = 0.74;

/// Whether a page is on its way.
enum Page {
    Still,
    Turning {
        elapsed: f32,
        seconds: f32,
        level: f32,
        position: f32,
        landed: bool,
        course: [Moment; TURN.len()],
    },
}

/// Book pages that somebody nearby turns now and then.
pub(crate) struct Pages {
    random: Random,
    rest: Rest,
    page: Page,
    drops: Drops,
    creaks: Arrivals,
    flutter: Wander,
    air: Biquad,
    air_level: f32,
    spot: Spot,
    hall: Space,
}

impl Pages {
    const CREAKS_PER_SECOND: f32 = 420.0;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            page: Page::Still,
            drops: Drops::new(random.fork()),
            creaks: Arrivals::new(&mut random, Self::CREAKS_PER_SECOND),
            flutter: Wander::new(random.fork(), 0.07),
            air: Biquad::band_pass(2_600.0, 0.7),
            air_level: 0.0,
            spot: Spot::at(0.0),
            hall: Space::new(0.9, 3_000.0),
            random,
        }
    }

    /// How this sheet moves: some are pulled over with one crisp bend, others slide along.
    fn course(random: &mut Random) -> [Moment; TURN.len()] {
        TURN.map(|usual| Moment {
            rustle: usual.rustle * random.between_ratio(0.25, 1.5),
            air: usual.air * random.between_ratio(0.4, 1.4),
            pitch: usual.pitch * random.between_ratio(0.8, 1.25),
            ..usual
        })
    }

    /// The state of a turn at a share of its length.
    fn moment(course: &[Moment; TURN.len()], along: f32) -> Moment {
        let next = course
            .iter()
            .position(|moment| moment.at > along)
            .unwrap_or(course.len() - 1)
            .max(1);
        let (from, to) = (&course[next - 1], &course[next]);
        let share = ((along - from.at) / (to.at - from.at)).clamp(0.0, 1.0);
        let mix = |from: f32, to: f32| from + (to - from) * share;
        moment(
            along,
            mix(from.rustle, to.rustle),
            mix(from.air, to.air),
            mix(from.pitch, to.pitch),
        )
    }

    /// One tiny fold of the paper that gives way.
    fn creak(&mut self, offset: usize, position: f32, level: f32) {
        let random = &mut self.random;
        let heard = random.distance_loudness(7.0);
        let place = Place::at(position + 0.12 * random.noise(), 0.42);
        // Small folds snap, and large ones give a duller clap.
        let small = random.unit() * (1.0 - 0.1 * heard).max(0.0);
        self.drops.impact(
            offset,
            place,
            0.000_25 + 0.000_5 * (1.0 - small),
            [Burst {
                body: 260.0 + 1_700.0 * small,
                top: 2_600.0 + 4_000.0 * small,
                level: 0.07 * level * heard,
                decay: random.between(0.000_6, 0.002) + 0.000_7 * heard,
            }],
        );
    }

    fn land(&mut self, position: f32, level: f32) {
        self.drops.impact(
            0,
            Place::at(position, 0.4),
            0.004,
            [
                Burst {
                    body: 130.0,
                    top: 620.0,
                    level: 0.42 * level,
                    decay: 0.020,
                },
                Burst {
                    body: 900.0,
                    top: 2_800.0,
                    level: 0.10 * level,
                    decay: 0.016,
                },
            ],
        );
    }

    /// Moves the page on and returns how loud the air is.
    fn turn(&mut self, strength: f32) -> f32 {
        match &mut self.page {
            Page::Still => {
                if self.rest.is_over(&mut self.random, strength) {
                    let position = self.random.between(-0.75, 0.75);
                    self.spot = Spot::at(position);
                    self.page = Page::Turning {
                        elapsed: 0.0,
                        seconds: self.random.between(0.85, 1.6),
                        level: self.random.between_ratio(0.5, 1.0) * strength.sqrt(),
                        position,
                        landed: false,
                        course: Self::course(&mut self.random),
                    };
                }
                0.0
            }
            Page::Turning {
                elapsed,
                seconds,
                level,
                position,
                landed,
                course,
            } => {
                *elapsed += BLOCK_SECONDS;
                let along = *elapsed / *seconds;
                let (level, position) = (*level, *position);
                let now = Self::moment(course, along);
                let lands = !*landed && along >= LANDING;
                *landed |= lands;
                if along >= 1.0 {
                    self.page = Page::Still;
                }
                if lands {
                    self.land(position, level);
                }
                self.air.tune_band_pass(now.pitch, 0.75);
                let uneven = from_decibels(17.0 * self.flutter.advance());
                while let Some(offset) = self
                    .creaks
                    .next_in_block(&mut self.random, Self::CREAKS_PER_SECOND)
                {
                    if self.random.chance(now.rustle * uneven) {
                        self.creak(offset, position, level);
                    }
                }
                now.air * level * uneven.sqrt()
            }
        }
    }
}

impl Voice for Pages {
    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        let target = 0.085 * self.turn(strength);
        let share = smoothing(1.0 / RATE, 0.006);
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        self.drops.render(&mut dry);
        for (frame, sound) in block.iter_mut().zip(&mut dry) {
            self.air_level += share * (target - self.air_level);
            let air = self.air.process(self.random.noise()) * self.air_level;
            let heard = self.spot.hear(air);
            for ear in 0..2 {
                sound[ear] += heard[ear];
                frame[ear] += sound[ear];
                sound[ear] *= 0.3;
            }
        }
        self.hall.process(&dry, block);
    }
}

/// What the writing hand does, with the seconds left of it.
enum Hand {
    /// The tip is off the paper between two strokes, words, or thoughts.
    Lifted { left: f32 },
    /// The tip draws one line.
    Drawing {
        left: f32,
        seconds: f32,
        force: f32,
        pitch: f32,
    },
}

/// Somebody at the same table who writes with a pencil.
pub(crate) struct Pencil {
    random: Random,
    hand: Hand,
    /// Strokes left in the word, words left in the line of thought.
    left: [u32; 2],
    drops: Drops,
    grain: [OnePole; 2],
    scratch: Biquad,
    ceiling: OnePole,
    wood: Biquad,
    speed: f32,
    drift: Wander,
    spot: Spot,
    room: Space,
}

impl Pencil {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            hand: Hand::Lifted { left: 0.6 },
            left: [0, 0],
            drops: Drops::new(random.fork()),
            grain: [OnePole::low_pass(40.0), OnePole::low_pass(520.0)],
            scratch: Biquad::band_pass(2_800.0, 0.8),
            ceiling: OnePole::low_pass(4_200.0),
            wood: Biquad::band_pass(330.0, 1.1),
            speed: 0.0,
            drift: Wander::new(random.fork(), 9.0),
            spot: Spot::at(random.between(0.2, 0.5)),
            room: Space::new(0.5, 3_000.0),
            random,
        }
    }

    /// Decides what comes after the present stroke or gap.
    fn follow(&mut self) {
        let random = &mut self.random;
        if matches!(self.hand, Hand::Lifted { .. }) {
            let [strokes, words] = &mut self.left;
            if *strokes == 0 {
                if *words == 0 {
                    *words = 3 + random.bits() % 9;
                }
                *words -= 1;
                *strokes = 3 + random.bits() % 9;
            }
            *strokes -= 1;
            let seconds = random.between_ratio(0.07, 0.2);
            let force = random.between_ratio(0.35, 1.0);
            if random.chance(0.35) {
                self.drops.impact(
                    0,
                    Place::at(0.35, 0.3),
                    0.001,
                    [Burst {
                        body: 260.0,
                        top: 1_300.0,
                        level: 0.05 * force,
                        decay: 0.005,
                    }],
                );
            }
            self.hand = Hand::Drawing {
                left: seconds,
                seconds,
                force,
                pitch: random.between_ratio(1_700.0, 2_900.0),
            };
        } else {
            let left = match self.left {
                [0, 0] => random.between(1.6, 6.5),
                [0, _] => random.between(0.16, 0.42),
                // Most strokes of a word flow into each other.
                _ if random.chance(0.6) => 0.012,
                _ => random.between(0.03, 0.08),
            };
            self.hand = Hand::Lifted { left };
        }
    }

    /// Moves the hand on and returns how fast the tip moves over the paper.
    fn write(&mut self) -> f32 {
        let (Hand::Lifted { left } | Hand::Drawing { left, .. }) = &mut self.hand;
        *left -= BLOCK_SECONDS;
        if *left <= 0.0 {
            self.follow();
        }
        match self.hand {
            Hand::Lifted { .. } => 0.0,
            Hand::Drawing {
                left,
                seconds,
                force,
                pitch,
            } => {
                let along = 1.0 - left / seconds;
                let speed = (4.0 * along * (1.0 - along)).max(0.0).powf(0.8);
                self.scratch
                    .tune_band_pass(pitch * (0.62 + 0.3 * speed + 0.22 * along), 0.8);
                speed * force
            }
        }
    }
}

impl Voice for Pencil {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let target = self.write() * from_decibels(2.5 * self.drift.advance()) * strength;
        let share = smoothing(1.0 / RATE, 0.007);
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        self.drops.render(&mut dry);
        for (frame, sound) in block.iter_mut().zip(&mut dry) {
            self.speed += share * (target - self.speed);
            let noise = self.random.noise();
            // The tooth of the paper makes the tip catch and slip.
            let [floor, ceiling] = &mut self.grain;
            let tooth = floor.high(ceiling.low(self.random.noise()));
            let rough = (0.35 + 7.0 * tooth.abs()) * self.speed;
            let line = self.ceiling.low(self.scratch.process(noise * rough));
            let desk = self.wood.process(noise * rough);
            let heard = self.spot.hear(0.11 * line + 0.07 * desk);
            for ear in 0..2 {
                sound[ear] = sound[ear] * strength + heard[ear];
                frame[ear] += sound[ear];
                sound[ear] *= 0.22;
            }
        }
        self.room.process(&dry, block);
    }
}
