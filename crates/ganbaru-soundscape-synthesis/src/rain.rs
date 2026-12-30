//! Rain, heard from different places.

use crate::Voice;
use crate::drops::{Bubble, Drops, Impact, Place, Tone};
use crate::dsp::{Arrivals, Block, Random, Wander, from_decibels};
use crate::field::{DropField, FieldBand, FieldDrops};
use crate::room::Room;

const fn band(frequency: f32, level: f32, drops: f32, ring: f32, shared: f32) -> FieldBand {
    FieldBand {
        frequency,
        level,
        drops,
        ring,
        shared,
    }
}

/// Drops that land close enough to be told apart, at a rate that follows the rain.
struct Shower {
    random: Random,
    arrivals: Arrivals,
    drops: Drops,
    per_second: f32,
}

impl Shower {
    fn new(mut random: Random, per_second: f32) -> Self {
        Self {
            arrivals: Arrivals::new(&mut random, per_second),
            drops: Drops::new(random.fork()),
            random,
            per_second,
        }
    }

    /// Lets `land` place every drop of this block, then adds the block to `output`.
    fn render(
        &mut self,
        output: &mut Block,
        strength: f32,
        mut land: impl FnMut(&mut Drops, &mut Random, usize, f32),
    ) {
        let per_second = self.per_second * strength;
        let loudness = strength.sqrt();
        while let Some(offset) = self.arrivals.next_in_block(&mut self.random, per_second) {
            land(&mut self.drops, &mut self.random, offset, loudness);
        }
        self.drops.render(output);
    }
}

/// Rain on open ground: a hush of far drops with near ones breaking on stone and soil.
pub(crate) struct OpenRain {
    field: DropField,
    shower: Shower,
    near: f32,
}

impl OpenRain {
    pub(crate) fn steady(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(68.0, -38.0, 0.15, 0.030, 0.95),
                    band(145.0, -33.0, 0.25, 0.024, 0.93),
                    band(310.0, -28.5, 0.45, 0.017, 0.85),
                    band(660.0, -26.5, 0.60, 0.008, 0.55),
                    band(1_400.0, -26.5, 0.65, 0.004_5, 0.18),
                    band(2_900.0, -28.0, 0.62, 0.002_4, 0.03),
                    band(5_800.0, -31.5, 0.55, 0.001_4, 0.0),
                    band(11_500.0, -36.5, 0.50, 0.001_1, 0.0),
                ],
                FieldDrops {
                    per_second: 1_100.0,
                    nearest: 14.0,
                    rise: 0.000_5,
                    drift: 3.5,
                    sheets: 3.0,
                },
            ),
            shower: Shower::new(random.fork(), 9.0),
            near: 0.045,
        }
    }

    pub(crate) fn heavy(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(68.0, -34.0, 0.10, 0.034, 0.95),
                    band(145.0, -29.5, 0.18, 0.026, 0.93),
                    band(310.0, -26.5, 0.30, 0.018, 0.87),
                    band(660.0, -25.5, 0.42, 0.009, 0.55),
                    band(1_400.0, -26.0, 0.50, 0.005, 0.18),
                    band(2_900.0, -27.5, 0.50, 0.002_8, 0.03),
                    band(5_800.0, -31.0, 0.45, 0.001_8, 0.0),
                    band(11_500.0, -36.0, 0.40, 0.001_4, 0.0),
                ],
                FieldDrops {
                    per_second: 2_200.0,
                    nearest: 12.0,
                    rise: 0.000_5,
                    drift: 4.0,
                    sheets: 3.5,
                },
            ),
            shower: Shower::new(random.fork(), 22.0),
            near: 0.045,
        }
    }
}

impl Voice for OpenRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.field.render(block, strength);
        let near = self.near;
        self.shower
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(6.0);
                let place = Place::random(random, 1.0, heard / 6.0);
                let size = random.unit();
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: near * heard * loudness,
                        attack: 0.000_15,
                        decay: 0.0025 + 0.0055 * size,
                        body: 1_400.0 - 900.0 * size,
                    },
                    &[Tone {
                        frequency: random.between_ratio(260.0, 700.0),
                        decay: 0.004 + 0.006 * size,
                        level: 0.55 * size,
                    }],
                );
            });
    }
}

/// Rain that falls some way off, or outside a closed room: soft, dark, and without single drops.
pub(crate) struct DistantRain {
    field: DropField,
}

impl DistantRain {
    pub(crate) fn new(random: Random) -> Self {
        Self {
            field: DropField::new(
                random,
                &[
                    band(70.0, -34.0, 0.05, 0.060, 0.95),
                    band(150.0, -28.5, 0.10, 0.050, 0.90),
                    band(320.0, -25.5, 0.14, 0.036, 0.78),
                    band(680.0, -26.0, 0.16, 0.024, 0.40),
                    band(1_450.0, -29.5, 0.16, 0.016, 0.10),
                    band(3_000.0, -35.0, 0.14, 0.010, 0.0),
                    band(6_200.0, -43.0, 0.10, 0.008, 0.0),
                ],
                FieldDrops {
                    per_second: 260.0,
                    nearest: 6.0,
                    rise: 0.002,
                    drift: 5.0,
                    sheets: 4.0,
                },
            ),
        }
    }
}

impl Voice for DistantRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.field.render(block, strength);
    }
}

/// Rain through trees: soft taps on leaves, and bigger drops that fall from them.
pub(crate) struct LeafRain {
    field: DropField,
    taps: Shower,
    falling: Shower,
    room: Room,
}

impl LeafRain {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(120.0, -35.0, 0.25, 0.024, 0.92),
                    band(250.0, -28.0, 0.45, 0.018, 0.85),
                    band(530.0, -26.5, 0.60, 0.012, 0.60),
                    band(1_100.0, -27.0, 0.62, 0.007, 0.28),
                    band(2_300.0, -28.0, 0.60, 0.004_5, 0.08),
                    band(4_700.0, -31.0, 0.55, 0.003, 0.0),
                    band(9_600.0, -37.0, 0.50, 0.002, 0.0),
                ],
                FieldDrops {
                    per_second: 700.0,
                    nearest: 15.0,
                    rise: 0.000_6,
                    drift: 4.0,
                    sheets: 3.0,
                },
            ),
            taps: Shower::new(random.fork(), 34.0),
            falling: Shower::new(random.fork(), 1.6),
            room: Room::new(0.5, 3_200.0, 0.22),
        }
    }
}

impl Voice for LeafRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.field.render(block, strength);
        self.taps
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(7.0);
                let place = Place::random(random, 1.0, heard / 7.0);
                // A leaf gives way, so the tap is soft and ends in a dull, short flap.
                let size = random.unit();
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: 0.026 * heard * loudness,
                        attack: 0.000_35,
                        decay: 0.003 + 0.007 * size,
                        body: 900.0 - 500.0 * size,
                    },
                    &[
                        Tone {
                            frequency: random.between_ratio(220.0, 620.0),
                            decay: 0.005 + 0.007 * size,
                            level: 0.7,
                        },
                        Tone {
                            frequency: random.between_ratio(800.0, 2_000.0),
                            decay: 0.003,
                            level: 0.35,
                        },
                    ],
                );
            });
        // What gathers on a leaf keeps falling at its own pace, whatever the rain does.
        self.falling
            .render(block, strength.sqrt(), |drops, random, offset, loudness| {
                let heard = random.distance_loudness(3.0);
                let place = Place::random(random, 1.0, heard / 4.0);
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: 0.075 * heard * loudness,
                        attack: 0.000_5,
                        decay: random.between(0.008, 0.016),
                        body: 300.0,
                    },
                    &[Tone {
                        frequency: random.between_ratio(130.0, 320.0),
                        decay: random.between(0.010, 0.020),
                        level: 0.9,
                    }],
                );
            });
        self.room.process(block);
    }
}

/// Rain on a window, heard from inside: glass taps over the muffled rain behind it.
pub(crate) struct WindowRain {
    outside: DropField,
    taps: Shower,
    gust: Wander,
    room: Room,
}

impl WindowRain {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            outside: DropField::new(
                random.fork(),
                &[
                    band(70.0, -36.0, 0.10, 0.060, 0.95),
                    band(150.0, -30.5, 0.15, 0.050, 0.90),
                    band(320.0, -30.0, 0.22, 0.036, 0.70),
                    band(680.0, -34.0, 0.24, 0.022, 0.35),
                    band(1_450.0, -40.0, 0.22, 0.013, 0.08),
                    band(3_000.0, -47.0, 0.20, 0.009, 0.0),
                    band(6_200.0, -56.0, 0.15, 0.007, 0.0),
                ],
                FieldDrops {
                    per_second: 200.0,
                    nearest: 8.0,
                    rise: 0.001_6,
                    drift: 4.5,
                    sheets: 3.5,
                },
            ),
            taps: Shower::new(random.fork(), 38.0),
            gust: Wander::new(random.fork(), 2.2),
            room: Room::new(0.32, 4_200.0, 0.34),
        }
    }
}

impl Voice for WindowRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.outside.render(block, strength);
        // Wind throws drops at the pane in flurries.
        let flurry = from_decibels(9.0 * self.gust.advance());
        self.taps.render(
            block,
            strength * flurry,
            |drops, random, offset, loudness| {
                let heard = random.distance_loudness(6.0);
                let place = Place::random(random, 0.8, heard / 15.0);
                let size = random.unit();
                // The pane itself thumps low and dull while the struck spot ticks.
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: 0.075 * heard * loudness.min(1.6),
                        attack: 0.000_3,
                        decay: 0.002 + 0.004 * size,
                        body: 1_000.0 - 500.0 * size,
                    },
                    &[
                        Tone {
                            frequency: random.between_ratio(190.0, 420.0),
                            decay: 0.010 + 0.010 * size,
                            level: 0.55 * size,
                        },
                        Tone {
                            frequency: random.between_ratio(700.0, 1_700.0),
                            decay: 0.004 + 0.004 * size,
                            level: 0.55,
                        },
                        Tone {
                            frequency: random.between_ratio(1_900.0, 3_600.0),
                            decay: 0.003,
                            level: 0.22,
                        },
                    ],
                );
            },
        );
        self.room.process(block);
    }
}

/// Resonances a roof has; a drop rings the few near the spot it hits.
const ROOF_MODES: usize = 24;

/// Rain on a roof, heard from the room below: a dense patter with a wooden, drum-like body.
pub(crate) struct RoofRain {
    field: DropField,
    patter: Shower,
    modes: [f32; ROOF_MODES],
    room: Room,
}

impl RoofRain {
    pub(crate) fn new(mut random: Random) -> Self {
        let mut modes = [0.0; ROOF_MODES];
        for (index, mode) in modes.iter_mut().enumerate() {
            let place = index as f32 / (ROOF_MODES - 1) as f32;
            *mode = 170.0 * 14.0_f32.powf(place) * random.between(0.94, 1.06);
        }
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(100.0, -32.0, 0.25, 0.030, 0.93),
                    band(215.0, -27.0, 0.40, 0.024, 0.84),
                    band(450.0, -26.0, 0.55, 0.016, 0.60),
                    band(950.0, -28.0, 0.58, 0.009, 0.28),
                    band(2_000.0, -31.5, 0.55, 0.005, 0.09),
                    band(4_200.0, -37.0, 0.50, 0.003_5, 0.0),
                    band(8_800.0, -45.0, 0.45, 0.002_5, 0.0),
                ],
                FieldDrops {
                    per_second: 900.0,
                    nearest: 13.0,
                    rise: 0.000_8,
                    drift: 3.5,
                    sheets: 3.0,
                },
            ),
            patter: Shower::new(random.fork(), 45.0),
            modes,
            room: Room::new(0.42, 2_800.0, 0.38),
        }
    }
}

impl Voice for RoofRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.field.render(block, strength);
        let modes = &self.modes;
        self.patter
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(6.0);
                let place = Place::random(random, 1.0, heard / 7.0);
                let size = random.unit();
                let spot = (random.unit() * (ROOF_MODES - 8) as f32) as usize;
                let tone = |step: usize, decay: f32, level: f32| Tone {
                    frequency: modes[spot + step],
                    decay: decay * (0.7 + 0.6 * size),
                    level,
                };
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: 0.034 * heard * loudness,
                        attack: 0.000_25,
                        decay: 0.002 + 0.004 * size,
                        body: 800.0,
                    },
                    &[
                        tone(0, 0.014, 0.75),
                        tone(3, 0.009, 0.50),
                        tone(7, 0.005, 0.30),
                    ],
                );
            });
        self.room.process(block);
    }
}

/// Adds the splash and the trapped bubbles of one drop that falls into water.
fn water_drop(
    drops: &mut Drops,
    random: &mut Random,
    offset: usize,
    place: Place,
    level: f32,
    pitch: (f32, f32),
) {
    drops.impact(
        offset,
        place,
        Impact {
            level: level * 0.30,
            attack: 0.000_2,
            decay: random.between(0.0015, 0.004),
            body: 1_800.0,
        },
        &[],
    );
    // The bubble closes a few milliseconds after the impact, and big drops trap more than one.
    let mut delay = random.between(0.004, 0.014);
    let mut loudness = level;
    let mut frequency = random.between_ratio(pitch.0, pitch.1);
    for _ in 0..3 {
        drops.bubble(
            offset + (delay * crate::dsp::RATE) as usize,
            place,
            Bubble {
                level: loudness,
                frequency,
                rise: random.between(0.02, 0.13),
                length: random.between(0.55, 1.0),
            },
        );
        if !random.chance(0.38) {
            break;
        }
        delay += random.between(0.008, 0.045);
        loudness *= random.between(0.3, 0.8);
        frequency *= random.between_ratio(0.8, 1.7);
    }
}

/// Rain into puddles: splashes with the short, round notes of air bubbles.
pub(crate) struct PuddleRain {
    field: DropField,
    splashes: Shower,
}

impl PuddleRain {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(380.0, -38.0, 0.30, 0.014, 0.75),
                    band(800.0, -33.5, 0.45, 0.009, 0.45),
                    band(1_650.0, -31.0, 0.52, 0.005_5, 0.15),
                    band(3_400.0, -31.0, 0.52, 0.003_5, 0.03),
                    band(7_000.0, -36.0, 0.50, 0.002_2, 0.0),
                    band(13_000.0, -42.0, 0.45, 0.001_6, 0.0),
                ],
                FieldDrops {
                    per_second: 700.0,
                    nearest: 13.0,
                    rise: 0.000_5,
                    drift: 3.5,
                    sheets: 3.0,
                },
            ),
            splashes: Shower::new(random.fork(), 26.0),
        }
    }
}

impl Voice for PuddleRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.field.render(block, strength);
        self.splashes
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(7.0);
                let place = Place::random(random, 1.0, heard / 7.0);
                let level = 0.024 * heard * loudness;
                water_drop(drops, random, offset, place, level, (650.0, 4_800.0));
            });
    }
}

/// One spot that water keeps dripping from.
struct Drip {
    /// Position from -1 to 1 and closeness from 0 to 1.
    place: Place,
    pitch: f32,
    level: f32,
    interval: f32,
    pace: Wander,
    /// Seconds until the next drop.
    remaining: f32,
}

/// Slow drips from an edge, each spot with its own pitch, place, and pace.
pub(crate) struct Dripping {
    random: Random,
    drops: Drops,
    drips: Vec<Drip>,
    room: Room,
}

impl Dripping {
    const SPOTS: usize = 6;

    pub(crate) fn new(mut random: Random) -> Self {
        let drips = (0..Self::SPOTS)
            .map(|index| {
                let near = 1.0 - index as f32 / Self::SPOTS as f32;
                let interval = random.between_ratio(0.55, 3.6);
                Drip {
                    place: Place::random(&mut random, 1.0, near * 0.7),
                    pitch: random.between_ratio(520.0, 1_900.0),
                    level: 0.75 * (0.35 + 0.65 * near),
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
            room: Room::new(0.7, 3_600.0, 0.36),
        }
    }
}

impl Voice for Dripping {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let seconds = block.len() as f32 / crate::dsp::RATE;
        for drip in &mut self.drips {
            let pace = from_decibels(7.0 * drip.pace.advance()) * strength;
            drip.remaining -= seconds * pace;
            if drip.remaining > 0.0 {
                continue;
            }
            // Drops from one edge are nearly regular, which is what tells them from rain.
            drip.remaining += drip.interval * self.random.between(0.86, 1.14);
            let offset = (self.random.unit() * (block.len() - 1) as f32) as usize;
            let level = drip.level * self.random.between(0.55, 1.0) * strength.sqrt();
            let pitch = (drip.pitch * 0.93, drip.pitch * 1.08);
            water_drop(
                &mut self.drops,
                &mut self.random,
                offset,
                drip.place,
                level,
                pitch,
            );
        }
        self.drops.render(block);
        self.room.process(block);
    }
}
