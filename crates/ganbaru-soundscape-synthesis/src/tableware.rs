//! Cups, saucers, plates, and spoons that people put down a few tables away.
//!
//! Glazed ware rings in many bands at once that share no pitch, and it falls silent within a quarter
//! of a second because a hand or a table holds it. Nothing touches down in one go: an edge lands
//! first, then the ware settles in ever smaller knocks, and each knock wakes other bands because it
//! hits another spot.

use std::f32::consts::TAU;

use crate::Voice;
use crate::dsp::{BLOCK_FRAMES, Block, Frame, OnePole, RATE, Random, decay_per_frame, pan_gains};
use crate::rests::Rest;
use crate::space::Space;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Shares of what is heard of a knock: the ringing, the clatter of rough glaze, and the blow itself.
const RING: f32 = 0.1;
const CLATTER: f32 = 3.0;
const BLOW: f32 = 0.05;
const TABLE: f32 = 0.5;
/// Glaze is rough on a small scale, so a knock is a cluster of tiny ones that takes this long to end.
const GRIT_SECONDS: f32 = 0.012;
const GRIT: f32 = 0.35;
/// How likely hands that put one thing down move another one next, and how soon, in seconds.
const ANOTHER_CHANCE: f32 = 0.4;
const ANOTHER_AFTER: [f32; 2] = [0.35, 2.2];
/// Seconds after which a landing is over for certain.
const LANDING_SECONDS: f32 = 1.6;

/// One band in which a piece rings.
#[derive(Clone, Copy, Default)]
struct Band {
    turn: f32,
    keep: f32,
    gain: f32,
    last: [f32; 2],
}

impl Band {
    /// `seconds` is the time to -60 dB.
    fn new(frequency: f32, seconds: f32) -> Self {
        let keep = 10.0_f32.powf(-3.0 / (seconds * RATE));
        let (sin, cos) = (TAU * frequency / RATE).sin_cos();
        Self {
            turn: 2.0 * keep * cos,
            keep: keep * keep,
            gain: sin,
            last: [0.0; 2],
        }
    }

    #[inline]
    fn process(&mut self, push: f32) -> f32 {
        let now = push * self.gain + self.turn * self.last[0] - self.keep * self.last[1];
        self.last = [now, self.last[0]];
        now
    }
}

/// What a piece of ware rings like.
struct Ware {
    /// The lowest band and the usual distance between bands, in hertz.
    lowest: f32,
    spacing: f32,
    seconds: f32,
    /// How much stronger the highest bands are than the lowest.
    bright: f32,
}

const CUP: Ware = Ware {
    lowest: 1_900.0,
    spacing: 620.0,
    seconds: 0.06,
    bright: 1.0,
};
const SAUCER: Ware = Ware {
    lowest: 1_250.0,
    spacing: 480.0,
    seconds: 0.068,
    bright: 0.9,
};
const PLATE: Ware = Ware {
    lowest: 720.0,
    spacing: 400.0,
    seconds: 0.056,
    bright: 0.7,
};
const SPOON: Ware = Ware {
    lowest: 2_900.0,
    spacing: 1_300.0,
    seconds: 0.056,
    bright: 1.2,
};

const MOST_BANDS: usize = 22;
const HIGHEST_BAND: f32 = 13_000.0;

/// One cup, saucer, plate, or spoon.
#[derive(Clone, Copy, Default)]
struct Piece {
    bands: [Band; MOST_BANDS],
    weights: [f32; MOST_BANDS],
    count: usize,
    bright: f32,
}

impl Piece {
    /// `hold` is how long the piece rings relative to the usual, by how loosely it is held.
    fn new(random: &mut Random, ware: &Ware, hold: f32) -> Self {
        let mut piece = Self {
            bright: ware.bright,
            ..Self::default()
        };
        let mut frequency = ware.lowest * random.between(0.9, 1.1);
        for (index, band) in piece.bands.iter_mut().enumerate() {
            let seconds = ware.seconds
                * hold
                * random.between_ratio(0.5, 1.8)
                * (3_000.0 / frequency).powf(0.4);
            *band = Band::new(frequency, seconds);
            piece.count = index + 1;
            // Round things ring in close pairs, because nothing is perfectly round.
            frequency += if index % 2 == 0 {
                random.between(0.02, 0.06) * frequency
            } else {
                ware.spacing * random.between(0.7, 2.1)
            };
            if frequency > HIGHEST_BAND {
                break;
            }
        }
        piece
    }

    /// The next knock lands on another spot, which wakes the bands in other shares.
    fn move_spot(&mut self, random: &mut Random) {
        for (index, weight) in self.weights[..self.count].iter_mut().enumerate() {
            let height = index as f32 / self.count as f32;
            let share = random.between(0.08, 1.0) * (1.0 + (self.bright - 1.0) * height);
            *weight = if random.chance(0.5) { share } else { -share };
        }
    }

    #[inline]
    fn process(&mut self, push: f32) -> f32 {
        let bands = self.bands[..self.count].iter_mut();
        bands
            .zip(&self.weights)
            .map(|(band, weight)| band.process(push * weight))
            .sum()
    }
}

#[derive(Clone, Copy, Default)]
struct Knock {
    /// Seconds after the knock before it.
    wait: f32,
    force: f32,
    /// Seconds of contact: a hard touch is short.
    contact: f32,
}

const MOST_KNOCKS: usize = 8;

/// The knocks of one landing, in order.
#[derive(Default)]
struct Knocks {
    list: [Knock; MOST_KNOCKS],
    count: usize,
    next: usize,
    /// Seconds since the last knock.
    elapsed: f32,
}

impl Knocks {
    fn add(&mut self, wait: f32, force: f32, contact: f32) {
        if self.count < MOST_KNOCKS {
            self.list[self.count] = Knock {
                wait,
                force,
                contact,
            };
            self.count += 1;
        }
    }

    /// Ware that comes to rest: each knock is weaker and sooner than the one before.
    fn settle(&mut self, random: &mut Random, mut force: f32, mut gap: f32, times: u32) {
        for _ in 0..times {
            force *= random.between(0.3, 0.75);
            gap *= random.between(0.45, 0.9);
            let contact = random.between(0.000_18, 0.000_4);
            self.add(gap.max(0.004), force, contact);
        }
    }

    /// Moves on by one frame and returns a knock that starts now.
    #[inline]
    fn advance(&mut self) -> Option<Knock> {
        self.elapsed += 1.0 / RATE;
        let knock = *self.list[..self.count].get(self.next)?;
        if self.elapsed < knock.wait {
            return None;
        }
        self.next += 1;
        self.elapsed = 0.0;
        Some(knock)
    }
}

/// The push of the knock under way.
#[derive(Default)]
struct Push {
    /// Share of the contact that is still to come, and how much of it one frame takes.
    left: f32,
    step: f32,
    force: f32,
}

impl Push {
    fn of(knock: &Knock) -> Self {
        Self {
            left: 1.0,
            step: 1.0 / (knock.contact * RATE),
            force: knock.force,
        }
    }

    #[inline]
    fn advance(&mut self) -> f32 {
        if self.left <= 0.0 {
            return 0.0;
        }
        let push = self.force * self.step * 8.0 * (1.0 - (TAU * self.left).cos());
        self.left -= self.step;
        push
    }
}

/// One piece that is put on another.
struct Landing {
    pieces: [Piece; 2],
    knocks: Knocks,
    push: Push,
    grit: f32,
    grit_keep: f32,
    table: Band,
    table_share: f32,
    /// The edges between which clatter is heard.
    clatter: [OnePole; 2],
    far: OnePole,
    gains: Frame,
    blocks_left: usize,
}

impl Landing {
    fn silent() -> Self {
        Self {
            pieces: [Piece::default(); 2],
            knocks: Knocks::default(),
            push: Push::default(),
            grit: 0.0,
            grit_keep: decay_per_frame(GRIT_SECONDS),
            table: Band::default(),
            table_share: 0.0,
            clatter: [OnePole::low_pass(7_000.0), OnePole::low_pass(1_200.0)],
            far: OnePole::low_pass(6_000.0),
            gains: [0.0; 2],
            blocks_left: 0,
        }
    }

    fn start(&mut self, random: &mut Random) {
        let distance = random.unit();
        self.far.tune(8_500.0 - 4_000.0 * distance);
        let level = random.between(0.55, 1.0) * (1.0 - 0.5 * distance);
        self.gains = pan_gains(random.between(-0.8, 0.8)).map(|gain| gain * level);
        self.table = Band::new(random.between(190.0, 330.0), random.between(0.05, 0.09));
        self.knocks = Knocks::default();
        let knocks = &mut self.knocks;
        let pick = random.unit();
        let (wares, table_share) = if pick < 0.5 {
            // A cup goes back on its saucer: the edge first, then the whole foot.
            let edge = random.between(0.25, 0.6);
            knocks.add(0.002, edge, random.between(0.000_2, 0.000_4));
            let gap = random.between(0.035, 0.12);
            let foot = random.between(0.7, 1.0);
            knocks.add(gap, foot, random.between(0.000_22, 0.000_45));
            let times = 2 + random.bits() % 4;
            knocks.settle(random, 0.8, gap, times);
            ([&CUP, &SAUCER], 0.12)
        } else if pick < 0.75 {
            // A plate or a full cup goes on the table.
            knocks.add(0.002, 0.8, random.between(0.000_25, 0.000_45));
            let gap = random.between(0.03, 0.08);
            let times = 2 + random.bits() % 4;
            knocks.settle(random, 0.6, gap, times);
            let ware = if random.chance(0.5) { &PLATE } else { &CUP };
            ([ware, &SAUCER], 0.3)
        } else {
            // A spoon is laid on a saucer.
            knocks.add(0.002, 0.5, random.between(0.000_15, 0.000_25));
            let gap = random.between(0.05, 0.11);
            let times = 2 + random.bits() % 3;
            knocks.settle(random, 0.6, gap, times);
            ([&SPOON, &SAUCER], 0.05)
        };
        let hold = random.between(0.5, 1.2);
        self.pieces = wares.map(|ware| Piece::new(random, ware, hold));
        self.table_share = table_share;
        self.blocks_left = (LANDING_SECONDS / BLOCK_SECONDS) as usize;
    }

    fn render(&mut self, random: &mut Random, block: &mut Block, strength: f32) {
        if self.blocks_left == 0 {
            return;
        }
        self.blocks_left -= 1;
        for frame in block {
            if let Some(knock) = self.knocks.advance() {
                self.push = Push::of(&knock);
                self.grit = self.grit.max(knock.force);
                for piece in &mut self.pieces {
                    piece.move_spot(random);
                }
            }
            let push = self.push.advance();
            self.grit *= self.grit_keep;
            let rough = random.noise() * self.grit * GRIT;
            let [upper, lower] = &mut self.pieces;
            let ringing = 0.6 * upper.process(push + rough) + lower.process(push + rough);
            let [high_edge, low_edge] = &mut self.clatter;
            let clatter = low_edge.high(high_edge.low(rough));
            let sound = ringing * RING
                + clatter * CLATTER
                + push * BLOW
                + self.table.process(push) * self.table_share * TABLE;
            let heard = self.far.low(sound) * strength;
            frame[0] += heard * self.gains[0];
            frame[1] += heard * self.gains[1];
        }
    }
}

/// Ware that is put down now and then.
pub(crate) struct Tableware {
    random: Random,
    rest: Rest,
    /// Two landings may overlap, and `turn` is the one that starts next.
    landings: [Landing; 2],
    turn: usize,
    /// Seconds until the same hands put down another piece, if they do.
    another: Option<f32>,
    room: Space,
}

impl Tableware {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            landings: std::array::from_fn(|_| Landing::silent()),
            turn: 0,
            another: None,
            room: Space::new(0.5, 5_500.0),
            random,
        }
    }

    /// Whether a piece is put down in this block.
    fn is_due(&mut self, strength: f32) -> bool {
        let another = self.another.map(|left| left - BLOCK_SECONDS);
        self.another = another.filter(|left| *left > 0.0);
        let same_hands = another.is_some() && self.another.is_none();
        self.rest.is_over(&mut self.random, strength) || same_hands
    }
}

impl Voice for Tableware {
    fn render(&mut self, block: &mut Block, strength: f32) {
        if self.is_due(strength) {
            let random = &mut self.random;
            self.landings[self.turn].start(random);
            self.turn = 1 - self.turn;
            self.another = random
                .chance(ANOTHER_CHANCE)
                .then(|| random.between(ANOTHER_AFTER[0], ANOTHER_AFTER[1]));
        }
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        for landing in &mut self.landings {
            landing.render(&mut self.random, &mut dry, strength);
        }
        for (frame, sound) in block.iter_mut().zip(&dry) {
            frame[0] += sound[0] * 0.5;
            frame[1] += sound[1] * 0.5;
        }
        self.room.process(&dry, block);
    }

    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }
}
