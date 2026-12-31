//! What rain hits near the listener.
//!
//! A surface voice is only the water that lands on that surface. The rain around it is a layer of
//! its own, so a mix never holds the same rain twice.
//!
//! The shape of the impacts follows field recordings of single drops on stone, tiles, windows, and
//! leaves. Three things in them tell a real surface from a plastic one:
//!
//! - Stone, tiles, and leaves have no pitch. The water that breaks on them is a burst of noise whose
//!   highs die first, and a tuned note in it sounds like a hollow box.
//! - Glass does ring, but in hundreds of damped modes at once (see `pane`).
//! - The drops one can tell apart stand 10 to 17 dB above a bed of smaller and farther ones, and
//!   not alone in silence.

use crate::Voice;
use crate::drops::{Bubble, Burst, Drops, Place};
use crate::dsp::{Block, RATE, Random, Wander, from_decibels};
use crate::pane::Pane;
use crate::room::Room;
use crate::shower::{Gusts, Shower};

fn frames(seconds: f32) -> usize {
    (seconds * RATE) as usize
}

const fn burst(body: f32, top: f32, level: f32, decay: f32) -> Burst {
    Burst {
        body,
        top,
        level,
        decay,
    }
}

/// How water breaks on a material: from its weight at the bottom to its spatter at the top.
struct Splat {
    /// Seconds it takes to rise.
    attack: f32,
    bursts: [Burst; 3],
    /// How far the balance of its bursts differs between drops, in decibels to either side.
    variety: f32,
}

/// Wet paving stone: a flat, bright smack without a ring.
const PAVEMENT: Splat = Splat {
    attack: 0.000_4,
    bursts: [
        burst(180.0, 700.0, 0.55, 0.004_5),
        burst(700.0, 2_600.0, 0.80, 0.002_6),
        burst(2_600.0, 5_600.0, 0.60, 0.001_8),
    ],
    variety: 4.0,
};

/// Fired clay on mortar: heavy and dry, so the blow is dull and over at once.
const TILES: Splat = Splat {
    attack: 0.000_5,
    bursts: [
        burst(120.0, 480.0, 1.30, 0.005),
        burst(420.0, 1_300.0, 1.00, 0.003),
        burst(1_300.0, 3_200.0, 0.30, 0.001_6),
    ],
    variety: 3.5,
};

/// A limp leaf: hardly any weight, only the soft tick of water that spreads on it.
const LEAF: Splat = Splat {
    attack: 0.000_7,
    bursts: [
        burst(300.0, 900.0, 0.30, 0.004),
        burst(900.0, 3_000.0, 0.80, 0.002_2),
        burst(2_800.0, 6_000.0, 0.60, 0.001_8),
    ],
    variety: 5.0,
};

impl Splat {
    /// Adds one drop. `pitch` shifts all edges, so that small drops sound lighter than big ones.
    fn land(
        &self,
        drops: &mut Drops,
        random: &mut Random,
        offset: usize,
        place: Place,
        level: f32,
        pitch: f32,
    ) {
        let bursts = self.bursts.map(|burst| Burst {
            body: burst.body * pitch,
            top: burst.top * pitch,
            level: level * burst.level * from_decibels(self.variety * random.noise()),
            decay: burst.decay * random.between(0.75, 1.3),
        });
        drops.impact(offset, place, self.attack, bursts);
    }
}

/// Scatters the droplets that a drop bursts into. They land around it within `spread` seconds.
fn spatter(
    drops: &mut Drops,
    random: &mut Random,
    offset: usize,
    place: Place,
    level: f32,
    spread: f32,
    count: usize,
) {
    for _ in 0..count {
        let delay = random.wait(spread).min(4.0 * spread);
        drops.impact(
            offset + frames(0.003 + delay),
            place,
            0.000_4,
            [Burst {
                body: random.between_ratio(900.0, 2_200.0),
                top: random.between_ratio(3_000.0, 6_500.0),
                level: level * random.between(0.3, 1.0) * (-delay / (1.5 * spread)).exp(),
                decay: random.between(0.000_8, 0.002_2),
            }],
        );
    }
}

/// Drops on foliage: a soft patter that stays under the rain, with a clearer pat now and then.
pub(crate) struct LeafDrops {
    patter: Shower,
    breeze: Gusts,
    trees: Room,
}

impl LeafDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            patter: Shower::new(random.fork(), 420.0),
            breeze: Gusts::new(random.fork(), 5.0, 2.6),
            trees: Room::new(0.5, 2_600.0, 0.18),
        }
    }
}

impl Voice for LeafDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        // A breeze shakes the leaves, so many let go of their water at once.
        let strength = strength * self.breeze.advance();
        self.patter
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(4.5);
                let place = Place::random(random, 1.0, heard / 8.0);
                let pitch = random.between_ratio(0.7, 1.35);
                let level = 0.075 * heard * loudness;
                LEAF.land(drops, random, offset, place, level, pitch);
                // A close leaf springs back and shakes off what the drop left on it.
                if heard > 3.0 {
                    let count = random.between(2.0, 6.0) as usize;
                    spatter(drops, random, offset, place, 0.35 * level, 0.016, count);
                }
            });
        self.trees.process(block);
    }
}

/// Drops that the wind throws at a window, heard from inside.
pub(crate) struct GlassDrops {
    taps: Shower,
    gusts: Gusts,
    pane: Pane,
    room: Room,
}

impl GlassDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            taps: Shower::new(random.fork(), 150.0),
            gusts: Gusts::new(random.fork(), 7.0, 2.0),
            pane: Pane::new(&mut random),
            room: Room::new(0.32, 3_400.0, 0.24),
        }
    }
}

impl Voice for GlassDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.gusts.advance();
        let pane = &self.pane;
        self.taps
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(7.0);
                let place = Place::random(random, 0.7, 0.8);
                // Big drops are louder and push longer.
                let contact = random.between_ratio(1_100.0, 3_200.0) * heard.powf(-0.15);
                let level = 0.5 * heard * loudness.min(1.6);
                drops.strike(offset, place, contact, pane.struck(random, level));
            });
        self.room.process(block);
    }
}

/// Drops on a roof of clay tiles, heard from the room below: a dense, dull, dry patter.
pub(crate) struct RoofDrops {
    patter: Shower,
    gusts: Gusts,
    room: Room,
}

impl RoofDrops {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            patter: Shower::new(random.fork(), 320.0),
            gusts: Gusts::new(random.fork(), 3.5, 2.4),
            room: Room::new(0.36, 1_800.0, 0.26),
        }
    }
}

impl Voice for RoofDrops {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.gusts.advance();
        self.patter
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(5.0);
                let place = Place::random(random, 1.0, heard / 5.0);
                let pitch = random.between_ratio(0.75, 1.4);
                TILES.land(drops, random, offset, place, 0.3 * heard * loudness, pitch);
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
                    0.000_6,
                    [Burst {
                        body: 500.0,
                        top: 2_600.0,
                        level: level * 2.4,
                        decay: random.between(0.003, 0.007),
                    }],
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
    /// How small and light its drops sound.
    pitch: f32,
    level: f32,
    /// Seconds between two drops at the usual pace.
    interval: f32,
    pace: Wander,
    /// Seconds until the next drop.
    remaining: f32,
}

/// Drips from an eave that smack on wet pavement, over the fine patter of what falls around them.
pub(crate) struct PavementDrips {
    random: Random,
    drops: Drops,
    drips: Vec<Drip>,
    patter: Shower,
    weather: Gusts,
    street: Room,
}

impl PavementDrips {
    const SPOTS: usize = 14;

    pub(crate) fn new(mut random: Random) -> Self {
        let drips = (0..Self::SPOTS)
            .map(|index| {
                let near = 1.0 - index as f32 / Self::SPOTS as f32;
                let interval = random.between_ratio(0.9, 4.5);
                Drip {
                    place: Place::random(&mut random, 1.0, 0.2 + 0.4 * near),
                    pitch: random.between_ratio(0.75, 1.3),
                    level: 0.25 + 0.75 * near * near,
                    interval,
                    pace: Wander::new(random.fork(), 9.0),
                    remaining: random.unit() * interval,
                }
            })
            .collect();
        Self {
            drops: Drops::new(random.fork()),
            patter: Shower::new(random.fork(), 220.0),
            weather: Gusts::new(random.fork(), 4.0, 3.0),
            random,
            drips,
            street: Room::new(0.38, 2_600.0, 0.20),
        }
    }
}

impl Voice for PavementDrips {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = strength * self.weather.advance();
        let seconds = block.len() as f32 / RATE;
        for drip in &mut self.drips {
            let pace = from_decibels(7.0 * drip.pace.advance()) * strength;
            drip.remaining -= seconds * pace;
            if drip.remaining > 0.0 {
                continue;
            }
            // Drops from one edge come nearly regularly, which tells them from rain, but not so
            // regularly that they tick like a clock.
            let random = &mut self.random;
            drip.remaining += drip.interval * random.between(0.7, 1.3);
            let offset = (random.unit() * (block.len() - 1) as f32) as usize;
            let level = drip.level * random.between(0.5, 1.0) * strength.sqrt();
            let pitch = drip.pitch * random.between_ratio(0.9, 1.1);
            PAVEMENT.land(&mut self.drops, random, offset, drip.place, level, pitch);
            let count = random.between(8.0, 18.0) as usize;
            spatter(
                &mut self.drops,
                random,
                offset,
                drip.place,
                0.3 * level,
                0.012,
                count,
            );
        }
        self.drops.render(block);
        self.patter
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(4.0);
                let place = Place::random(random, 1.0, heard / 10.0);
                let pitch = random.between_ratio(0.9, 1.6);
                PAVEMENT.land(
                    drops,
                    random,
                    offset,
                    place,
                    0.055 * heard * loudness,
                    pitch,
                );
            });
        self.street.process(block);
    }
}
