//! Somebody who walks through a quiet hall in soft shoes, and is gone.
//!
//! A step is a dull knock of the heel, then the rest of the sole that rolls down, and now and then a
//! brush against the floor. Left and right shoes differ a little, no two steps land the same, and the
//! walker is always on the way somewhere, because steps that linger make a listener look up.

use std::f32::consts::PI;

use crate::Voice;
use crate::dsp::{BLOCK_FRAMES, Biquad, Block, OnePole, RATE, Random, decay_per_frame, pan_gains};
use crate::rests::Rest;
use crate::space::Space;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Shares of what is heard of a step.
const HEEL: f32 = 1.5;
const SOLE: f32 = 0.25;
const GRIT: f32 = 0.02;
const BRUSH: f32 = 0.02;
/// Share of a step that comes straight to the listener instead of from the walls.
const DIRECT: f32 = 0.7;
/// Bands in which the floor answers a heel, in hertz.
const HEEL_BANDS: [f32; 3] = [170.0, 330.0, 620.0];
/// Seconds that a heel presses on the floor, and how hard it lands after it bounces.
const HEEL_SECONDS: f32 = 0.001_6;
const BOUNCE_FORCE: f32 = 0.6;
/// Grains of dust that a shoe grinds each second, and how long one sounds.
const GRAINS_PER_SECOND: f32 = 3_000.0;
const GRAIN_SECONDS: f32 = 0.000_8;
/// Seconds that the heel grinds, and the width in time of the rolling sole and of a brush.
const GRIND_SECONDS: f32 = 0.01;
const SOLE_SECONDS: f32 = 0.012;
const BRUSH_SECONDS: f32 = 0.035;
/// Seconds from the rolled sole to the middle of a brush.
const BRUSH_AFTER: f32 = 0.05;
/// Seconds between the last step and the end of a walk.
const LEAVING_SECONDS: f32 = 0.5;

/// How one shoe sounds on the floor.
struct Shoe {
    heel: [Biquad; HEEL_BANDS.len()],
    shares: [f32; HEEL_BANDS.len()],
    sole: Biquad,
    brush: Biquad,
}

impl Shoe {
    fn new(random: &mut Random, size: f32) -> Self {
        Self {
            heel: HEEL_BANDS
                .map(|band| Biquad::band_pass(band * size * random.between(0.92, 1.08), 2.0)),
            shares: [
                random.between(0.5, 0.9),
                random.between(0.8, 1.2),
                random.between(0.35, 0.7),
            ],
            sole: Biquad::band_pass(620.0 * size * random.between(0.85, 1.2), 0.7),
            brush: Biquad::band_pass(2_300.0 * size * random.between(0.8, 1.25), 0.6),
        }
    }
}

/// One step, from the heel to the end of its brush.
struct Step {
    /// Seconds since the heel landed.
    since: f32,
    heel: f32,
    sole: f32,
    brush: f32,
    /// Seconds after which the heel lands again and the sole is down.
    bounce: f32,
    roll: f32,
}

impl Step {
    fn new(random: &mut Random) -> Self {
        Self {
            since: 0.0,
            heel: random.between(0.7, 1.1),
            sole: random.between(0.35, 0.8),
            brush: if random.chance(0.3) {
                random.between(0.3, 1.0)
            } else {
                random.between(0.0, 0.2)
            },
            bounce: random.between(0.007, 0.013),
            roll: random.between(0.075, 0.12),
        }
    }

    /// The push of the heel on the floor.
    #[inline]
    fn heel(&self) -> f32 {
        let push = |after: f32| {
            let part = (self.since - after) / HEEL_SECONDS;
            if (0.0..1.0).contains(&part) {
                (part * PI).sin()
            } else {
                0.0
            }
        };
        self.heel * (push(0.0) + BOUNCE_FORCE * push(self.bounce))
    }

    /// How hard the shoe grinds the dust on the floor.
    #[inline]
    fn grind(&self) -> f32 {
        if self.since < self.roll {
            let landing = (self.since / 0.002).min(1.0);
            self.heel * landing * (-self.since / GRIND_SECONDS).exp()
        } else {
            let rolled = (self.since - self.roll) / SOLE_SECONDS;
            self.sole * (-rolled * rolled).exp()
        }
    }

    #[inline]
    fn brush(&self) -> f32 {
        let brushed = (self.since - self.roll - BRUSH_AFTER) / BRUSH_SECONDS;
        self.brush * (-brushed * brushed).exp()
    }
}

/// Somebody on the way through the hall.
struct Walk {
    shoes: [Shoe; 2],
    step: Step,
    steps: u32,
    taken: u32,
    /// Seconds between steps, and until the next one.
    pace: f32,
    wait: f32,
    /// Meters from the point of the way that is nearest to the listener, and that point's distance.
    along: f32,
    nearest: f32,
    /// Meters per second.
    speed: f32,
    /// 1 for a walk from left to right, and -1 for the other way.
    side: f32,
    /// How much dust is under the shoes.
    dust: f32,
}

impl Walk {
    fn new(random: &mut Random) -> Self {
        let size = random.between_ratio(0.8, 1.2);
        let steps = 7 + random.bits() % 8;
        let pace = random.between(0.5, 0.6);
        let speed = random.between(1.15, 1.45);
        let length = steps as f32 * pace * speed;
        Self {
            shoes: std::array::from_fn(|_| Shoe::new(random, size)),
            step: Step::new(random),
            steps,
            taken: 1,
            pace,
            wait: pace,
            along: -length * random.between(0.25, 0.75),
            nearest: random.between(3.0, 5.5),
            speed,
            side: if random.chance(0.5) { 1.0 } else { -1.0 },
            dust: random.between_ratio(0.5, 1.6),
        }
    }

    /// Moves on by one block.
    fn advance(&mut self, random: &mut Random) {
        self.along += self.speed * BLOCK_SECONDS;
        self.wait -= BLOCK_SECONDS;
        if self.wait <= 0.0 && self.taken < self.steps {
            self.taken += 1;
            self.wait += self.pace * random.between(0.95, 1.05);
            self.step = Step::new(random);
        }
    }

    fn is_over(&self) -> bool {
        self.taken == self.steps && self.step.since > LEAVING_SECONDS
    }

    fn distance(&self) -> f32 {
        self.nearest.hypot(self.along)
    }

    /// Loudness by distance. The first and the last steps come from around a corner.
    fn level(&self) -> f32 {
        let from_corner = self.taken.min(self.steps + 1 - self.taken);
        3.0 / self.distance() * (from_corner as f32 / 3.0).min(1.0)
    }
}

/// Steps that pass by now and then.
pub(crate) struct Footsteps {
    random: Random,
    rest: Rest,
    walk: Option<Walk>,
    far: OnePole,
    dust: OnePole,
    grain: f32,
    grain_keep: f32,
    hall: Space,
}

impl Footsteps {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            walk: None,
            far: OnePole::low_pass(3_500.0),
            dust: OnePole::low_pass(6_000.0),
            grain: 0.0,
            grain_keep: decay_per_frame(GRAIN_SECONDS),
            hall: Space::new(0.7, 3_200.0),
            random,
        }
    }

    fn render_walk(&mut self, walk: &mut Walk, block: &mut Block, strength: f32) {
        let random = &mut self.random;
        walk.advance(random);
        let distance = walk.distance();
        self.far.tune(4_500.0 / (0.4 + 0.15 * distance));
        let level = walk.level() * strength;
        let gains = pan_gains(0.8 * walk.side * walk.along / distance).map(|gain| gain * level);
        let step = &mut walk.step;
        let shoe = &mut walk.shoes[walk.taken as usize % 2];
        for frame in block {
            step.since += 1.0 / RATE;
            let push = step.heel();
            let heel: f32 = shoe
                .heel
                .iter_mut()
                .zip(shoe.shares)
                .map(|(band, share)| band.process(push) * share)
                .sum();
            self.grain *= self.grain_keep;
            if random.chance(GRAINS_PER_SECOND / RATE) {
                self.grain = random.unit();
            }
            let noise = random.noise();
            let grit = noise * (0.25 + self.grain) * walk.dust * step.grind();
            let sound = heel * HEEL
                + shoe.sole.process(grit) * SOLE
                + self.dust.low(grit) * GRIT
                + shoe.brush.process(noise * step.brush()) * BRUSH;
            let heard = self.far.low(sound);
            frame[0] += heard * gains[0];
            frame[1] += heard * gains[1];
        }
    }
}

impl Voice for Footsteps {
    fn render(&mut self, block: &mut Block, strength: f32) {
        // Nobody else sets off while somebody walks.
        if self.walk.is_none() && self.rest.is_over(&mut self.random, strength) {
            self.walk = Some(Walk::new(&mut self.random));
        }
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        if let Some(mut walk) = self.walk.take() {
            self.render_walk(&mut walk, &mut dry, strength);
            self.walk = (!walk.is_over()).then_some(walk);
        }
        for (frame, sound) in block.iter_mut().zip(&dry) {
            frame[0] += sound[0] * DIRECT;
            frame[1] += sound[1] * DIRECT;
        }
        self.hall.process(&dry, block);
    }

    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }
}
