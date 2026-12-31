//! The crockery and the coffee machine of a café, heard from a table away from the bar.

use std::f32::consts::{PI, TAU};

use crate::Voice;
use crate::drops::{Burst, Drops, Place};
use crate::dsp::{
    Arrivals, BLOCK_FRAMES, Biquad, Block, OnePole, RATE, Random, Wander, from_decibels, sine,
    smoothing, turned,
};
use crate::rests::Rest;
use crate::space::{Space, Spot};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
const ANSWER_FRAMES: usize = 4_096;
/// Decay times after which a mode is inaudible (-60 dB).
const TAIL_DECAYS: f32 = 6.9;

/// What a piece of crockery is made like.
struct Shape {
    /// Lowest modes in hertz.
    lowest: [f32; 2],
    /// Pitch of its modes relative to the lowest one.
    modes: [f32; 5],
    /// Loss per second that the hand, the coffee, or the table takes.
    held: f32,
    /// Share of its energy that the clay itself loses, per radian.
    loss: f32,
}

const CUP: Shape = Shape {
    lowest: [1_750.0, 2_350.0],
    modes: [1.0, 2.24, 3.71, 5.18, 6.4],
    held: 42.0,
    loss: 0.008,
};
const SAUCER: Shape = Shape {
    lowest: [980.0, 1_380.0],
    modes: [1.0, 2.31, 3.05, 4.12, 6.05],
    held: 85.0,
    loss: 0.012,
};

/// Several pieces of one shape, each as it answers a blow.
struct Pieces {
    answers: [Box<[f32]>; Pieces::COUNT],
}

impl Pieces {
    const COUNT: usize = 6;

    fn new(random: &mut Random, shape: &Shape) -> Self {
        Self {
            answers: std::array::from_fn(|_| Self::answer(random, shape)),
        }
    }

    fn answer(random: &mut Random, shape: &Shape) -> Box<[f32]> {
        let mut answer = vec![0.0; ANSWER_FRAMES].into_boxed_slice();
        let lowest = random.between_ratio(shape.lowest[0], shape.lowest[1]);
        for mode in shape.modes {
            // A handle or an uneven rim splits every mode in two.
            let split = random.between(1.012, 1.05);
            let first = lowest * mode * random.between(0.97, 1.03);
            for frequency in [first, first * split] {
                let level = random.between(0.35, 1.0) * mode.powf(-0.35);
                let loss = shape.held + PI * shape.loss * frequency;
                let step = TAU * frequency / RATE;
                let radius = (-loss / RATE).exp();
                let audible = (TAIL_DECAYS / loss * RATE) as usize;
                let (turn, damp) = (2.0 * radius * step.cos(), radius * radius);
                let (mut now, mut before) = (0.0, -level * step.sin() / radius);
                for sample in answer.iter_mut().take(audible) {
                    *sample += now;
                    (now, before) = (turn * now - damp * before, now);
                }
            }
        }
        let power = answer.iter().map(|sample| sample * sample).sum::<f32>();
        let scale = 1.0 / power.max(f32::MIN_POSITIVE).sqrt();
        answer.iter_mut().for_each(|sample| *sample *= scale);
        answer
    }

    fn struck(
        &self,
        random: &mut Random,
        level: f32,
    ) -> impl ExactSizeIterator<Item = f32> + use<'_> {
        let piece = random.bits() as usize % Self::COUNT;
        self.answers[piece].iter().map(move |sample| sample * level)
    }
}

/// Cups that are put back on their saucers, and dishes that are cleared away.
pub(crate) struct Crockery {
    random: Random,
    cups: Pieces,
    saucers: Pieces,
    drops: Drops,
    moves: Arrivals,
    bustle: Wander,
    /// Dishes left to stack and the seconds until the next one.
    stack: (u32, f32),
    stack_place: f32,
    room: Space,
}

impl Crockery {
    const MOVES_PER_SECOND: f32 = 0.42;
    /// Moves are drawn at this rate, and only the share that is due is heard.
    const MOST_MOVES_PER_SECOND: f32 = 2.0;
    const LEVEL: f32 = 2.6;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            cups: Pieces::new(&mut random, &CUP),
            saucers: Pieces::new(&mut random, &SAUCER),
            drops: Drops::new(random.fork()),
            moves: Arrivals::new(&mut random, Self::MOST_MOVES_PER_SECOND),
            bustle: Wander::new(random.fork(), 6.0),
            stack: (0, 0.0),
            stack_place: 0.0,
            room: Space::new(0.6, 3_800.0),
            random,
        }
    }

    /// Something is put down: a first touch and a few smaller ones while it settles.
    fn put_down(&mut self, offset: usize, position: f32, level: f32, on_wood: bool) {
        let random = &mut self.random;
        let place = Place::at(position, random.between(0.12, 0.38));
        let mut level = level * Self::LEVEL;
        let mut late = offset;
        let mut gap = random.between(0.026, 0.062);
        let touches = 1 + random.bits() % if on_wood { 2 } else { 4 };
        self.drops.impact(
            offset,
            place,
            0.002_5,
            [Burst {
                body: 110.0,
                top: 420.0,
                level: level * if on_wood { 1.5 } else { 0.5 },
                decay: random.between(0.010, 0.018),
            }],
        );
        for _ in 0..touches {
            let hard = random.between(3_200.0, 6_200.0);
            let ring = if on_wood { 0.3 } else { 1.0 };
            let force = level * ring * random.between(0.5, 1.0);
            let cup = self.cups.struck(random, force);
            self.drops.strike(late, place, hard, cup);
            if !on_wood {
                let force = level * random.between(0.4, 0.9);
                let saucer = self.saucers.struck(random, force);
                self.drops.strike(late, place, hard, saucer);
            }
            late += (gap * RATE) as usize;
            gap *= random.between(0.5, 0.85);
            level *= random.between(0.3, 0.65);
        }
    }

    fn act(&mut self, offset: usize, strength: f32) {
        let random = &mut self.random;
        let heard = random.distance_loudness(3.2) / 3.2;
        let level = heard.max(0.34) * strength.sqrt();
        let position = random.noise() * 0.9;
        let kind = random.unit();
        if kind < 0.07 && self.stack.0 == 0 {
            self.stack = (3 + random.bits() % 4, 0.0);
            self.stack_place = position;
        } else {
            self.put_down(offset, position, level, kind > 0.72);
        }
    }

    fn stack_dishes(&mut self, strength: f32) {
        let (left, wait) = &mut self.stack;
        if *left == 0 {
            return;
        }
        *wait -= BLOCK_SECONDS;
        if *wait <= 0.0 {
            *left -= 1;
            *wait = self.random.between(0.16, 0.6);
            let level = self.random.between(0.22, 0.42) * strength.sqrt();
            self.put_down(0, self.stack_place, level, false);
        }
    }
}

impl Voice for Crockery {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let rate = Self::MOVES_PER_SECOND * strength * from_decibels(9.0 * self.bustle.advance());
        while let Some(offset) = self
            .moves
            .next_in_block(&mut self.random, Self::MOST_MOVES_PER_SECOND)
        {
            if self.random.chance(rate / Self::MOST_MOVES_PER_SECOND) {
                self.act(offset, strength);
            }
        }
        self.stack_dishes(strength);
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        self.drops.render(&mut dry);
        for (frame, sound) in block.iter_mut().zip(&mut dry) {
            for ear in 0..2 {
                frame[ear] += sound[ear];
                sound[ear] *= 0.42;
            }
        }
        self.room.process(&dry, block);
    }
}

/// What the machine is doing.
#[derive(Clone, Copy)]
enum Task {
    /// The pump presses water through the coffee.
    Brew,
    /// Steam heats a jug of milk.
    Steam,
}

/// Whether the machine works, and since when.
enum Shift {
    Idle,
    Busy {
        task: Task,
        elapsed: f32,
        seconds: f32,
    },
}

/// An espresso machine behind the bar: a hum while it brews, a soft rush while it steams milk.
pub(crate) struct Espresso {
    random: Random,
    rest: Rest,
    shift: Shift,
    turns: f32,
    /// Loudness of the pump and of the steam: now, and the way to the next block.
    levels: [f32; 2],
    flutter: [Wander; 2],
    pump: Biquad,
    steam: [Biquad; 2],
    milk: Biquad,
    far: OnePole,
    spot: Spot,
    room: Space,
}

impl Espresso {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            shift: Shift::Idle,
            turns: 0.0,
            levels: [0.0; 2],
            flutter: [
                Wander::new(random.fork(), 0.05),
                Wander::new(random.fork(), 0.7),
            ],
            pump: Biquad::band_pass(480.0, 0.8),
            steam: [
                Biquad::high_pass(900.0, 0.6),
                Biquad::low_pass(3_600.0, 0.6),
            ],
            milk: Biquad::band_pass(420.0, 2.2),
            far: OnePole::low_pass(4_200.0),
            spot: Spot::at(random.between(-0.6, 0.6)),
            room: Space::new(0.6, 3_200.0),
            random,
        }
    }

    /// Loudness that the pump and the steam should have now.
    fn work(&mut self, strength: f32) -> [f32; 2] {
        match &mut self.shift {
            Shift::Idle => {
                if self.rest.is_over(&mut self.random, strength) {
                    let (task, seconds) = if self.random.chance(0.5) {
                        (Task::Brew, self.random.between(12.0, 19.0))
                    } else {
                        (Task::Steam, self.random.between(6.0, 11.0))
                    };
                    self.shift = Shift::Busy {
                        task,
                        elapsed: 0.0,
                        seconds,
                    };
                }
                [0.0; 2]
            }
            Shift::Busy {
                task,
                elapsed,
                seconds,
            } => {
                *elapsed += BLOCK_SECONDS;
                let along = *elapsed / *seconds;
                // Everything comes and goes slowly, so that nobody looks up.
                let swell = (*elapsed / 2.2)
                    .min((*seconds - *elapsed) / 1.8)
                    .clamp(0.0, 1.0);
                let level = swell * swell * (3.0 - 2.0 * swell) * strength;
                let levels = match task {
                    Task::Brew => [level, 0.0],
                    Task::Steam => {
                        // Milk sounds deeper as it gets hot.
                        self.milk.tune_band_pass(620.0 - 260.0 * along, 2.2);
                        [0.0, level]
                    }
                };
                if along >= 1.0 {
                    self.shift = Shift::Idle;
                }
                levels
            }
        }
    }
}

impl Voice for Espresso {
    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        let targets = self.work(strength);
        let quick = from_decibels(3.0 * self.flutter[0].advance());
        let slow = from_decibels(1.5 * self.flutter[1].advance());
        let share = smoothing(1.0 / RATE, 0.02);
        let targets = [targets[0] * slow, targets[1] * quick * slow];
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        for (frame, sound) in block.iter_mut().zip(&mut dry) {
            for (level, target) in self.levels.iter_mut().zip(targets) {
                *level += share * (target - *level);
            }
            let noise = self.random.noise();
            self.turns = turned(self.turns, 50.0 / RATE);
            let double = turned(self.turns, self.turns);
            let hum = 0.4 * sine(self.turns)
                + sine(double)
                + 0.45 * sine(turned(double, double))
                + 0.3 * sine(turned(double, self.turns));
            let pump = 0.022 * hum + 0.20 * self.pump.process(noise);
            let [floor, ceiling] = &mut self.steam;
            let steam =
                0.13 * ceiling.process(floor.process(noise)) + 0.26 * self.milk.process(noise);
            let sample = self.far.low(pump * self.levels[0] + steam * self.levels[1]);
            let heard = self.spot.hear(sample);
            for ear in 0..2 {
                frame[ear] += heard[ear] * 0.7;
                sound[ear] = heard[ear] * 0.5;
            }
        }
        self.room.process(&dry, block);
    }
}
