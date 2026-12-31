//! Steady machines that people like to work next to.

use crate::Voice;
use crate::drops::{Burst, Drops, Place};
use crate::dsp::{
    BLOCK_FRAMES, Biquad, Block, OnePole, RATE, Random, Wander, from_decibels, sine, turned,
};
use crate::room::Room;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// The air that a fan pushes through the ducts of a building.
pub(crate) struct Ventilation {
    random: Random,
    ducts: [Duct; 2],
    swell: Wander,
    level: f32,
    turns: [f32; 2],
}

/// The filters between the fan and one ear.
struct Duct {
    low: Biquad,
    body: Biquad,
    bends: [Biquad; 2],
    /// What the grille and the way through the room let past.
    grille: OnePole,
    room: Biquad,
}

impl Duct {
    fn new(shift: f32) -> Self {
        Self {
            low: Biquad::low_pass(120.0, 0.7),
            body: Biquad::low_pass(520.0, 0.6),
            bends: [
                Biquad::band_pass(290.0 * shift, 2.4),
                Biquad::band_pass(640.0 * shift, 2.8),
            ],
            grille: OnePole::low_pass(700.0),
            room: Biquad::low_pass(2_600.0, 0.5),
        }
    }

    #[inline]
    fn carry(&mut self, noise: f32) -> f32 {
        let [first, second] = &mut self.bends;
        let air = 0.72 * self.low.process(noise)
            + 0.19 * self.body.process(noise)
            + 0.30 * first.process(noise)
            + 0.15 * second.process(noise)
            + 0.02 * self.grille.high(noise);
        self.room.process(air)
    }
}

impl Ventilation {
    /// Tones of the motor and of the blades that pass, in hertz. They stay under the air.
    const TONES: [f32; 2] = [98.0, 147.3];

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            ducts: [Duct::new(0.97), Duct::new(1.03)],
            swell: Wander::new(random.fork(), 6.0),
            level: 0.0,
            turns: [0.0; 2],
            random,
        }
    }
}

impl Voice for Ventilation {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let target = strength * from_decibels(0.9 * self.swell.advance());
        let step = (target - self.level) / BLOCK_FRAMES as f32;
        for frame in block {
            self.level += step;
            for (turns, tone) in self.turns.iter_mut().zip(Self::TONES) {
                *turns = turned(*turns, tone / RATE);
            }
            let motor = 0.016 * sine(self.turns[0]) + 0.009 * sine(self.turns[1]);
            let common = self.random.noise();
            for (duct, sample) in self.ducts.iter_mut().zip(frame) {
                let noise = 0.62 * common + 0.78 * self.random.noise();
                *sample += (duct.carry(noise) + motor) * self.level;
            }
        }
    }
}

/// One wheel pair, by its place along the train in meters and how loud it is inside.
struct Axle {
    along: f32,
    level: f32,
    position: f32,
}

const fn axle(along: f32, level: f32, position: f32) -> Axle {
    Axle {
        along,
        level,
        position,
    }
}

/// The wheels near the seat, then those of the next carriage and of the far end of this one.
const AXLES: [Axle; 6] = [
    axle(0.0, 1.0, 0.25),
    axle(2.6, 0.86, 0.15),
    axle(9.2, 0.42, 0.5),
    axle(11.8, 0.36, 0.55),
    axle(16.4, 0.17, -0.5),
    axle(19.0, 0.15, -0.55),
];

/// A train at night, heard from a seat in a quiet carriage.
pub(crate) struct Train {
    random: Random,
    /// Meters since the first wheel pair crossed the last rail joint.
    travelled: f32,
    pace: Wander,
    sway: [Wander; 2],
    drops: Drops,
    rumble: [Biquad; 2],
    floor: [Biquad; 2],
    roll: [Biquad; 2],
    levels: [f32; 2],
    walls: [OnePole; 2],
    carriage: Room,
}

impl Train {
    const RAIL_METERS: f32 = 25.0;
    const METERS_PER_SECOND: f32 = 16.5;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            travelled: 0.0,
            pace: Wander::new(random.fork(), 14.0),
            sway: [
                Wander::new(random.fork(), 1.1),
                Wander::new(random.fork(), 1.7),
            ],
            drops: Drops::new(random.fork()),
            rumble: [Biquad::low_pass(75.0, 0.8), Biquad::low_pass(75.0, 0.8)],
            floor: [Biquad::high_pass(34.0, 0.7), Biquad::high_pass(34.0, 0.7)],
            roll: [
                Biquad::band_pass(210.0, 0.45),
                Biquad::band_pass(210.0, 0.45),
            ],
            levels: [0.0; 2],
            walls: [OnePole::low_pass(1_300.0), OnePole::low_pass(1_300.0)],
            carriage: Room::new(0.28, 1_100.0, 0.3),
            random,
        }
    }

    /// Lets the wheel pairs that reach the joint in this block knock.
    fn cross_joints(&mut self, meters: f32, strength: f32) {
        let before = self.travelled;
        for axle in &AXLES {
            let reached = axle.along - before;
            if (0.0..meters).contains(&reached) {
                let offset = (reached / meters * BLOCK_FRAMES as f32) as usize;
                let level = axle.level * self.random.between(0.82, 1.1) * strength.sqrt();
                self.drops.impact(
                    offset,
                    Place::at(axle.position, 0.1),
                    0.005,
                    [
                        Burst {
                            body: 40.0,
                            top: 105.0,
                            level: 4.4 * level,
                            decay: 0.045,
                        },
                        Burst {
                            body: 150.0,
                            top: 620.0,
                            level: 2.2 * level,
                            decay: 0.026,
                        },
                    ],
                );
            }
        }
        self.travelled += meters;
        if self.travelled >= Self::RAIL_METERS {
            self.travelled -= Self::RAIL_METERS;
        }
    }
}

impl Voice for Train {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let pace = 1.0 + 0.09 * self.pace.advance();
        self.cross_joints(Self::METERS_PER_SECOND * pace * BLOCK_SECONDS, strength);
        self.drops.render(block);
        self.carriage.process(block);
        let sway = [self.sway[0].advance(), self.sway[1].advance()];
        let targets = [
            strength * from_decibels(2.6 * sway[0]),
            strength * from_decibels(2.2 * sway[1] + 20.0 * (pace - 1.0)),
        ];
        let steps = [0, 1].map(|part| (targets[part] - self.levels[part]) / BLOCK_FRAMES as f32);
        for frame in block {
            for (level, step) in self.levels.iter_mut().zip(steps) {
                *level += step;
            }
            let common = self.random.noise();
            for (ear, sample) in frame.iter_mut().enumerate() {
                let noise = 0.75 * common + 0.66 * self.random.noise();
                let low = self.floor[ear].process(self.rumble[ear].process(noise));
                let roll = self.walls[ear].low(self.roll[ear].process(noise));
                *sample += 0.95 * low * self.levels[0] + 0.15 * roll * self.levels[1];
            }
        }
    }
}
