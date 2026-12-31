//! A page of a book that somebody turns, a few tables away.
//!
//! A hand never bends a sheet in one move: it takes the corner, lets it slip, pulls, and lays the
//! page down. So a turn is a run of short, uneven swishes over a faint one that lasts, with a few dull
//! folds that give way in between, and a soft landing.

use crate::Voice;
use crate::dsp::{
    BLOCK_FRAMES, Biquad, Block, Frame, OnePole, RATE, Random, decay_per_frame, pan_gains,
};
use crate::rests::Rest;
use crate::space::Space;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Shares of what is heard of a turn: the body of the sheet, its edge, and its landing.
const BODY: f32 = 0.8;
const EDGE: f32 = 0.65;
const LANDING: f32 = 0.6;
const SWISH: f32 = 0.12;
/// Bands of the body, the edge, and the landing, in hertz.
const BODY_BAND: f32 = 1_900.0;
const EDGE_BAND: f32 = 5_200.0;
const LANDING_BAND: f32 = 190.0;
/// Moves that the hand makes in one turn.
const MOVES: usize = 7;
/// Folds that give way each second while the sheet bends at its hardest.
const FOLDS_PER_SECOND: f32 = 6.0;
const FOLD: f32 = 0.6;
/// How quickly the loudness of the swish drifts from block to block, and how far.
const DRIFT_PACE: f32 = 0.06;
const DRIFT: f32 = 1.77;
/// Seconds from the landing to the end of a turn, with a hand that may smooth the page.
const AFTER_LANDING: f32 = 1.2;

/// One stretch of a turn, in which the sheet bends with a rising and falling speed.
#[derive(Clone, Copy, Default)]
struct Bend {
    start: f32,
    seconds: f32,
    /// Share of the stretch at which the sheet bends fastest.
    peak: f32,
    force: f32,
    /// How much of the bend is heard as air.
    air: f32,
}

impl Bend {
    fn at(&self, time: f32) -> f32 {
        let part = (time - self.start) / self.seconds;
        if !(0.0..1.0).contains(&part) {
            return 0.0;
        }
        let bent = if part < self.peak {
            part / self.peak
        } else {
            (1.0 - part) / (1.0 - self.peak)
        };
        self.force * bent * bent * (3.0 - 2.0 * bent)
    }
}

/// One turned page.
struct Turn {
    time: f32,
    moves: [Bend; MOVES],
    /// The sheet that keeps brushing against the hand and the air until it lies down.
    brushing: Bend,
    /// The hand that smooths the page, for some readers.
    smoothing: Option<Bend>,
    lands_at: f32,
    landing: f32,
    /// Pitch of the sheet relative to the usual, by its size.
    size: f32,
    body: Biquad,
    edge: Biquad,
    low: Biquad,
    /// The fold that gives way now, with its own dull color.
    fold: Biquad,
    folding: f32,
    fold_keep: f32,
    far: OnePole,
    gains: Frame,
}

impl Turn {
    fn new(random: &mut Random) -> Self {
        let slowness = random.between_ratio(0.85, 1.2) * 0.9;
        let strongest = 2 + random.bits() as usize % 3;
        let mut at = 0.03;
        let moves = std::array::from_fn(|index| {
            let bend = Bend {
                start: at,
                seconds: random.between_ratio(0.045, 0.45) * slowness,
                peak: random.between(0.12, 0.6),
                force: if index == strongest {
                    1.0
                } else {
                    random.between_ratio(0.08, 0.6)
                },
                air: random.between(0.6, 1.4),
            };
            at += bend.seconds * random.between(0.45, 1.0);
            bend
        });
        let lands_at = at + 0.05;
        let brushing = Bend {
            start: 0.0,
            seconds: lands_at,
            peak: random.between(0.3, 0.7),
            force: 0.15,
            air: 1.0,
        };
        let smoothing = random.chance(0.5).then(|| Bend {
            start: lands_at + random.between(0.15, 0.4),
            seconds: random.between(0.25, 0.5),
            peak: 0.5,
            force: random.between(0.1, 0.25),
            air: 1.6,
        });
        let size = random.between_ratio(0.8, 1.25);
        let distance = random.unit();
        let level = 1.0 - 0.6 * distance;
        Self {
            time: 0.0,
            moves,
            brushing,
            smoothing,
            lands_at,
            landing: random.between(0.4, 1.0),
            size,
            body: Biquad::band_pass(BODY_BAND * size, 0.6),
            edge: Biquad::band_pass(EDGE_BAND * size, 0.6),
            low: Biquad::band_pass(LANDING_BAND * size, 0.7),
            fold: Biquad::band_pass(900.0, 0.7),
            folding: 0.0,
            fold_keep: 0.0,
            far: OnePole::low_pass(7_500.0 - 3_000.0 * distance),
            gains: pan_gains(random.between(-0.7, 0.7)).map(|gain| gain * level),
        }
    }

    /// How fast the sheet bends now, and how loud its swish is.
    fn bent(&self) -> (f32, f32) {
        let bends = self.moves.iter().chain([&self.brushing]);
        bends
            .chain(&self.smoothing)
            .fold((0.0, 0.0), |(speed, air), bend| {
                let now = bend.at(self.time);
                (speed + now, air + now * bend.air)
            })
    }

    fn render(&mut self, random: &mut Random, drift: f32, block: &mut Block, strength: f32) {
        let (speed, air) = self.bent();
        let air = air * SWISH * (2.0 * drift).exp();
        // A sheet sounds higher while it is stretched.
        let stretched = 0.8 + 0.4 * speed + 0.3 * drift;
        self.body
            .tune_band_pass(BODY_BAND * self.size * stretched, 0.6);
        if random.chance(speed * FOLDS_PER_SECOND * BLOCK_SECONDS) {
            self.fold
                .tune_band_pass(random.between_ratio(350.0, 2_600.0), 0.7);
            self.folding = random.between(0.2, 1.0) * FOLD;
            self.fold_keep = decay_per_frame(random.between(0.002, 0.007));
        }
        for frame in block {
            self.time += 1.0 / RATE;
            self.folding *= self.fold_keep;
            let noise = random.noise();
            let swish = noise * air;
            let sound = self.fold.process(noise * self.folding)
                + self.body.process(swish) * BODY
                + self.edge.process(swish) * EDGE
                + self.low.process(noise * self.landing()) * LANDING;
            let heard = self.far.low(sound) * strength;
            frame[0] += heard * self.gains[0];
            frame[1] += heard * self.gains[1];
        }
    }

    /// How hard the page falls on the others.
    #[inline]
    fn landing(&self) -> f32 {
        let since = self.time - self.lands_at;
        if since <= 0.0 {
            return 0.0;
        }
        self.landing * (since / 0.004).min(1.0) * (-since / 0.03).exp()
    }

    fn is_over(&self) -> bool {
        self.time > self.lands_at + AFTER_LANDING
    }
}

/// Pages that are turned now and then.
pub(crate) struct PageTurns {
    random: Random,
    rest: Rest,
    turn: Option<Turn>,
    drift: f32,
    room: Space,
}

impl PageTurns {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            turn: None,
            drift: 0.0,
            room: Space::new(0.3, 5_000.0),
            random,
        }
    }
}

impl Voice for PageTurns {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let random = &mut self.random;
        if self.turn.is_none() && self.rest.is_over(random, strength) {
            self.turn = Some(Turn::new(random));
        }
        self.drift += DRIFT_PACE * (random.noise() * DRIFT - self.drift);
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        if let Some(turn) = &mut self.turn {
            turn.render(random, self.drift, &mut dry, strength);
            if turn.is_over() {
                self.turn = None;
            }
        }
        for (frame, sound) in block.iter_mut().zip(&dry) {
            frame[0] += sound[0];
            frame[1] += sound[1];
        }
        self.room.process(&dry, block);
    }

    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }
}
