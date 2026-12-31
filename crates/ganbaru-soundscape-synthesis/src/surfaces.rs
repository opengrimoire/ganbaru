//! What rain hits near the listener.
//!
//! A surface voice is only the water that lands on that surface, with near silence between the drops.
//! The rain around it is a layer of its own, so a mix never holds the same rain twice.
//!
//! Spectrum, attack, and decay of each impact follow field recordings of single drops. All of them
//! rise in about half a millisecond and are dull: most of the sound lies below 2 kHz. The surfaces
//! differ in what rings after the impact.

use crate::Voice;
use crate::drops::{Bubble, Drops, Impact, Place, Tone};
use crate::dsp::{Block, RATE, Random, Wander, from_decibels};
use crate::room::Room;
use crate::shower::{Gusts, Shower};

fn frames(seconds: f32) -> usize {
    (seconds * RATE) as usize
}

/// Drops on foliage: soft, papery pats, and big drops that make a leaf spring back.
pub(crate) struct LeafDrops {
    taps: Shower,
    falling: Shower,
    breeze: Gusts,
    trees: Room,
}

impl LeafDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            taps: Shower::new(random.fork(), 110.0),
            falling: Shower::new(random.fork(), 3.2),
            breeze: Gusts::new(random.fork(), 6.0, 2.6),
            trees: Room::new(0.5, 2_600.0, 0.20),
        }
    }
}

impl Voice for LeafDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        // A breeze shakes the leaves, so many let go of their water at once.
        let strength = strength * self.breeze.advance();
        self.taps
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(3.2);
                let place = Place::random(random, 1.0, heard / 5.0);
                let size = random.unit();
                // A leaf is a small, limp drum, so it gives a hollow pat without a ring.
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: (0.22 + 0.30 * size) * heard * loudness,
                        attack: 0.000_5,
                        decay: 0.001_6 + 0.002 * size,
                        body: 800.0 - 380.0 * size,
                        top: 3_900.0 - 1_600.0 * size,
                    },
                    &[
                        Tone {
                            frequency: random.between_ratio(210.0, 480.0),
                            decay: 0.005 + 0.004 * size,
                            level: 0.02 + 0.03 * size,
                        },
                        Tone {
                            frequency: random.between_ratio(560.0, 1_250.0),
                            decay: 0.003,
                            level: 0.10,
                        },
                    ],
                );
            });
        // What gathers on a leaf keeps falling at its own pace, whatever the rain does.
        self.falling
            .render(block, strength.sqrt(), |drops, random, offset, loudness| {
                let heard = random.distance_loudness(1.8);
                let place = Place::random(random, 0.9, heard / 5.0);
                let level = 0.95 * heard * loudness;
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level,
                        attack: 0.000_7,
                        decay: random.between(0.003, 0.005),
                        body: 330.0,
                        top: 2_600.0,
                    },
                    &[
                        Tone {
                            frequency: random.between_ratio(120.0, 240.0),
                            decay: random.between(0.009, 0.014),
                            level: 0.04,
                        },
                        Tone {
                            frequency: random.between_ratio(380.0, 760.0),
                            decay: 0.005,
                            level: 0.10,
                        },
                    ],
                );
                // The leaf springs back and brushes its neighbours.
                let mut delay = 0.012;
                for step in 0..random.between(3.0, 9.0) as usize {
                    delay += random.between(0.003, 0.018);
                    drops.impact(
                        offset + frames(delay),
                        place,
                        Impact {
                            level: level * random.between(0.10, 0.34) / (1.0 + 0.2 * step as f32),
                            attack: 0.000_8,
                            decay: random.between(0.001_5, 0.004),
                            body: 1_500.0,
                            top: 4_800.0,
                        },
                        &[],
                    );
                }
            });
        self.trees.process(block);
    }
}

/// Resonances a surface has; a drop rings the few near the spot it hits.
struct Modes<const COUNT: usize>([f32; COUNT]);

impl<const COUNT: usize> Modes<COUNT> {
    /// Modes from `low` to `high`, spread evenly over pitch and then moved off the grid.
    fn new(random: &mut Random, low: f32, high: f32) -> Self {
        Self(std::array::from_fn(|index| {
            let place = index as f32 / (COUNT - 1) as f32;
            low * (high / low).powf(place) * random.between(0.94, 1.06)
        }))
    }

    /// A random spot from which `reach` modes above it still exist.
    fn spot(&self, random: &mut Random, reach: usize) -> usize {
        ((random.unit() * (COUNT - reach) as f32) as usize).min(COUNT - reach - 1)
    }
}

/// Drops that the wind throws at a window, heard from inside: dull ticks with the body of the pane.
pub(crate) struct GlassDrops {
    taps: Shower,
    gusts: Gusts,
    pane: Modes<9>,
    room: Room,
}

impl GlassDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            taps: Shower::new(random.fork(), 60.0),
            gusts: Gusts::new(random.fork(), 8.0, 2.0),
            pane: Modes::new(&mut random, 190.0, 640.0),
            room: Room::new(0.32, 3_400.0, 0.30),
        }
    }
}

impl Voice for GlassDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.gusts.advance();
        let pane = &self.pane;
        self.taps
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(2.8);
                let place = Place::random(random, 0.7, heard / 9.0);
                let size = random.unit();
                let spot = pane.spot(random, 3);
                // The whole pane thumps low while the struck spot ticks.
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: (0.32 + 0.40 * size) * heard * loudness.min(1.6),
                        attack: 0.000_4,
                        decay: 0.001_2 + 0.002 * size,
                        body: 380.0,
                        top: 1_700.0,
                    },
                    &[
                        Tone {
                            frequency: pane.0[spot],
                            decay: 0.012 + 0.008 * size,
                            level: 0.02 + 0.035 * size,
                        },
                        Tone {
                            frequency: pane.0[spot + 3],
                            decay: 0.008,
                            level: 0.05,
                        },
                        Tone {
                            frequency: random.between_ratio(1_000.0, 2_300.0),
                            decay: 0.003,
                            level: 0.035,
                        },
                    ],
                );
            });
        self.room.process(block);
    }
}

/// Drops on a sheet metal roof, heard from the room below: a drumming that rings for a moment.
pub(crate) struct RoofDrops {
    patter: Shower,
    gusts: Gusts,
    sheet: Modes<28>,
    room: Room,
}

impl RoofDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            patter: Shower::new(random.fork(), 115.0),
            gusts: Gusts::new(random.fork(), 4.0, 2.4),
            sheet: Modes::new(&mut random, 330.0, 3_700.0),
            room: Room::new(0.42, 2_600.0, 0.36),
        }
    }
}

impl Voice for RoofDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.gusts.advance();
        let sheet = &self.sheet;
        self.patter
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(3.0);
                let place = Place::random(random, 1.0, heard / 4.5);
                let size = random.unit();
                let spot = sheet.spot(random, 13);
                let tone = |step: usize, decay: f32, level: f32| Tone {
                    frequency: sheet.0[spot + step],
                    decay: decay * (0.7 + 0.6 * size),
                    level,
                };
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: (0.20 + 0.34 * size) * heard * loudness,
                        attack: 0.000_4,
                        decay: 0.001_5 + 0.002_5 * size,
                        body: 650.0,
                        top: 4_600.0,
                    },
                    &[
                        tone(0, 0.032, 0.11),
                        tone(4, 0.027, 0.10),
                        tone(8, 0.020, 0.09),
                        tone(13, 0.013, 0.07),
                    ],
                );
            });
        self.room.process(block);
    }
}

/// Drops that fall into puddles: a small splash and the round note of a trapped air bubble.
pub(crate) struct PuddleDrops {
    splashes: Shower,
    gusts: Gusts,
}

impl PuddleDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            splashes: Shower::new(random.fork(), 15.0),
            gusts: Gusts::new(random.fork(), 5.0, 2.4),
        }
    }
}

impl Voice for PuddleDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.gusts.advance();
        self.splashes
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(3.4);
                let place = Place::random(random, 1.0, heard / 5.0);
                let level = 0.080 * heard * loudness;
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: level * 2.4,
                        attack: 0.000_6,
                        decay: random.between(0.003, 0.007),
                        body: 500.0,
                        top: 2_600.0,
                    },
                    &[],
                );
                // The bubble closes a few milliseconds after the impact, and big drops trap more
                // than one.
                let mut delay = random.between(0.005, 0.016);
                let mut loudness = level;
                let mut frequency = random.between_ratio(380.0, 1_300.0);
                for _ in 0..3 {
                    drops.bubble(
                        offset + frames(delay),
                        place,
                        Bubble {
                            level: loudness,
                            frequency,
                            rise: random.between(0.02, 0.10),
                            length: random.between(0.45, 0.8),
                        },
                    );
                    if !random.chance(0.35) {
                        break;
                    }
                    delay += random.between(0.010, 0.050);
                    loudness *= random.between(0.3, 0.7);
                    frequency *= random.between_ratio(0.8, 1.5);
                }
            });
    }
}

/// One spot of an edge that water keeps falling from.
struct Drip {
    place: Place,
    /// How big its drops are, from 0 to 1.
    size: f32,
    level: f32,
    /// Seconds between two drops at the usual pace.
    interval: f32,
    pace: Wander,
    /// Seconds until the next drop.
    remaining: f32,
}

/// Slow drips from an eave onto wet pavement: dull pats that break into a small spray.
pub(crate) struct PavementDrips {
    random: Random,
    drops: Drops,
    drips: Vec<Drip>,
    street: Room,
}

impl PavementDrips {
    const SPOTS: usize = 11;

    pub(crate) fn new(mut random: Random) -> Self {
        let drips = (0..Self::SPOTS)
            .map(|index| {
                let near = 1.0 - index as f32 / Self::SPOTS as f32;
                let interval = random.between_ratio(0.9, 4.5);
                Drip {
                    place: Place::random(&mut random, 1.0, 0.25 * near),
                    size: random.unit(),
                    level: 2.3 * (0.3 + 0.7 * near * near),
                    interval,
                    pace: Wander::new(random.fork(), 9.0),
                    remaining: random.unit() * interval,
                }
            })
            .collect();
        Self {
            drops: Drops::new(random.fork()),
            random,
            drips,
            street: Room::new(0.38, 2_200.0, 0.24),
        }
    }

    /// Adds one drop that breaks on stone under a thin film of water.
    fn pat(
        drops: &mut Drops,
        random: &mut Random,
        offset: usize,
        place: Place,
        level: f32,
        size: f32,
    ) {
        drops.impact(
            offset,
            place,
            Impact {
                level,
                attack: 0.000_8,
                decay: 0.002_6 + 0.002 * size,
                body: 330.0 - 150.0 * size,
                top: 2_100.0 - 800.0 * size,
            },
            // Stone does not ring. These two are so damped that they only give the pat its weight.
            &[
                Tone {
                    frequency: random.between_ratio(170.0, 330.0),
                    decay: 0.005 + 0.003 * size,
                    level: 0.03 + 0.05 * size,
                },
                Tone {
                    frequency: random.between_ratio(480.0, 900.0),
                    decay: 0.002_6,
                    level: 0.08,
                },
            ],
        );
        // The drop bursts into droplets that land around the spot.
        let mut delay = 0.004;
        for _ in 0..random.between(8.0, 18.0) as usize {
            delay += random.between(0.001, 0.007);
            drops.impact(
                offset + frames(delay),
                place,
                Impact {
                    level: level * random.between(0.10, 0.42) * (-delay / 0.035).exp(),
                    attack: 0.000_6,
                    decay: random.between(0.001, 0.003),
                    body: 900.0,
                    top: 2_700.0,
                },
                &[],
            );
        }
    }
}

impl Voice for PavementDrips {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let seconds = block.len() as f32 / RATE;
        for drip in &mut self.drips {
            let pace = from_decibels(7.0 * drip.pace.advance()) * strength;
            drip.remaining -= seconds * pace;
            if drip.remaining > 0.0 {
                continue;
            }
            // Drops from one edge come nearly regularly, which tells them from rain, but not so
            // regularly that they tick like a clock.
            drip.remaining += drip.interval * self.random.between(0.7, 1.3);
            let offset = (self.random.unit() * (block.len() - 1) as f32) as usize;
            let level = drip.level * self.random.between(0.5, 1.0) * strength.sqrt();
            let size = (drip.size + 0.2 * self.random.noise()).clamp(0.0, 1.0);
            Self::pat(
                &mut self.drops,
                &mut self.random,
                offset,
                drip.place,
                level,
                size,
            );
        }
        self.drops.render(block);
        self.street.process(block);
    }
}
