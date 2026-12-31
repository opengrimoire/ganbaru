//! Thunder, built from the shape of the lightning that causes it.
//!
//! A lightning channel is a crooked line several kilometers long, and every short piece of it sends
//! out one pressure wave. The waves leave together but arrive one after another, because each piece
//! is at its own distance. Where the channel runs across the line of sight, many waves arrive at
//! once and make a clap. Where it runs away from the listener, they spread into a rumble. The model
//! follows Ribner and Roy (1982), with the echoes of clouds and ground added as noise that follows
//! the energy of the waves.
//!
//! Thunder has little sound above a few kilohertz, so all of it is rendered at a quarter of the
//! output rate.

use crate::dsp::{
    BLOCK_FRAMES, Block, Frame, OnePole, RATE, Random, decay_per_frame, from_decibels, pan_gains,
};
use crate::{DEFAULT_PAUSE_SECONDS, Voice};

/// Output frames for each rendered frame.
const DIVISION: usize = 4;
const SLOW_RATE: f32 = RATE / DIVISION as f32;
const SLOW_FRAMES: usize = BLOCK_FRAMES / DIVISION;
const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Meters per second in cool, wet air.
const SPEED_OF_SOUND: f32 = 338.0;
/// Frames written ahead: the last stroke of a flash and the longest wave fit in it.
const AHEAD_FRAMES: usize = 4_096;
/// Time over which the ear takes sounds as one.
const MOMENT_SECONDS: f32 = 0.15;

/// A low-pass for sound at the slow rate.
fn slow_low_pass(frequency: f32) -> OnePole {
    OnePole::low_pass(frequency * DIVISION as f32)
}

/// What decays by `1/e` in `seconds` keeps after one slow frame.
fn slow_decay(seconds: f32) -> f32 {
    decay_per_frame(seconds / DIVISION as f32)
}

type Point = [f32; 3];

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: Point) -> f32 {
    dot(a, a).sqrt()
}

/// `direction` turned by a random amount, as a unit vector.
fn turned(random: &mut Random, direction: Point, amount: f32) -> Point {
    let bent = direction.map(|part| part + random.noise() * amount);
    let size = length(bent).max(1e-3);
    bent.map(|part| part / size)
}

/// The pressure wave of one short piece of channel, as it reaches the listener.
struct Wave {
    /// Seconds after the first wave.
    delay: f32,
    level: f32,
    /// Seconds from its front to its end.
    width: f32,
    /// Share of the width over which it rises, from a sharp crack to a soft push.
    softness: f32,
    gains: Frame,
}

impl Wave {
    /// What it adds to the mean energy of the moment in which it arrives.
    fn energy(&self) -> f32 {
        (self.level * self.level * self.width / MOMENT_SECONDS).max(f32::MIN_POSITIVE)
    }
}

/// A walk along a crooked channel, in meters around the listener.
struct Path {
    start: Point,
    heading: Point,
    meters: f32,
    /// Strength of its waves at the source.
    power: f32,
    /// How far it strays from its heading.
    crookedness: f32,
}

/// How a strike sounds from where the listener is.
#[derive(Clone, Copy)]
struct Strike {
    /// Meters from the listener to where it hits.
    distance: f32,
    /// Meters that the channel runs on through the clouds.
    spread: f32,
    level: f32,
}

/// Echoes of one kind of surroundings: noise that follows the energy of the waves.
struct Echo {
    /// Energy kept in each slow frame.
    keep: f32,
    level: f32,
    energy: Frame,
    tone: [[OnePole; 2]; 2],
}

impl Echo {
    /// `seconds` is how long its amplitude takes to fall to `1/e`.
    fn new(seconds: f32, cutoff: f32, level: f32) -> Self {
        let filters = || [slow_low_pass(cutoff), slow_low_pass(cutoff)];
        Self {
            keep: slow_decay(seconds * 0.5),
            level,
            energy: [0.0; 2],
            tone: [filters(), filters()],
        }
    }

    #[inline]
    fn next(&mut self, arriving: Frame, noise: Frame) -> Frame {
        std::array::from_fn(|ear| {
            self.energy[ear] = self.energy[ear] * self.keep + arriving[ear] * (1.0 - self.keep);
            let sound = noise[ear] * self.energy[ear].sqrt() * self.level;
            let [first, second] = &mut self.tone[ear];
            second.low(first.low(sound))
        })
    }
}

/// Thunder from strikes that are far enough away never to startle.
pub(crate) struct Thunder {
    random: Random,
    /// Seconds between the last wave of a strike and the next strike, on average.
    pause_seconds: f32,
    /// Share of a pause that is left until the next strike, once the last one is over.
    pause_left: f32,
    /// Waves of the current strike that have not arrived yet, latest first.
    waves: Vec<Wave>,
    /// Seconds since the first wave of the current strike.
    age: f32,
    /// Meters that the first wave of the current strike traveled.
    nearest: f32,
    /// Delay and level of the strokes of the current flash.
    strokes: [(f32, f32); Self::STROKES],
    /// Frames to come, as a ring that starts at `position`.
    ahead: Box<[Frame]>,
    position: usize,
    echoes: [Echo; 3],
    /// What the air between the listener and the sound lets through.
    air: [[OnePole; 2]; 2],
    /// Takes out what is too low to hear.
    floor: [[OnePole; 2]; 2],
    /// The last frames at the slow rate, between which the output is drawn.
    recent: [Frame; 4],
}

impl Thunder {
    const STROKES: usize = 3;
    /// Length of a pause as a share of the usual one: always, on average on top of that, and at most
    /// on top of that.
    const PAUSE: [f32; 3] = [1.0 / 3.0, 2.0 / 3.0, 2.0];
    /// Shares of a pause within which the first strike comes, so that thunder is heard soon after
    /// it is turned on.
    const FIRST_PAUSE: [f32; 2] = [0.03, 0.3];
    /// Waves of the longest channel.
    const MOST_WAVES: usize = 2_200;
    /// Meters between two bends of the channel.
    const STEP: f32 = 12.0;
    /// How much the front of a clap is held back, so that it does not startle.
    const CALM: f32 = 4.0;
    /// Energy of the murmur from which a strike swells, of its loudest moment.
    const MURMUR: f32 = 0.012;
    /// Energy that does not startle, of what the listener is used to.
    const SURPRISE: f32 = 4.0;
    /// How soon the listener gets used to a level.
    const ACCUSTOM_SECONDS: f32 = 0.6;
    /// Hertz that sound from three kilometers away reaches without loss.
    const AIR_EDGE: f32 = 950.0;

    pub(crate) fn new(mut random: Random) -> Self {
        let floor = || [slow_low_pass(38.0), slow_low_pass(38.0)];
        let [soonest, latest] = Self::FIRST_PAUSE;
        Self {
            pause_seconds: DEFAULT_PAUSE_SECONDS,
            pause_left: random.between(soonest, latest),
            waves: Vec::with_capacity(Self::MOST_WAVES),
            age: 0.0,
            nearest: 0.0,
            strokes: [(0.0, 0.0); Self::STROKES],
            ahead: vec![[0.0; 2]; AHEAD_FRAMES].into_boxed_slice(),
            position: 0,
            echoes: [
                Echo::new(0.1, 1_200.0, 1.6),
                Echo::new(0.5, 500.0, 1.6),
                Echo::new(2.6, 260.0, 1.3),
            ],
            air: Default::default(),
            floor: [floor(), floor()],
            recent: [[0.0; 2]; 4],
            random,
        }
    }

    fn start_strike(&mut self) {
        let random = &mut self.random;
        // Most of the area around the listener is far away, so most strikes are.
        let nearness = random.unit().powi(2);
        let strike = Strike {
            distance: 6_500.0 - 3_800.0 * nearness,
            spread: random.between(4_000.0, 10_000.0),
            level: from_decibels(-5.0 * (1.0 - nearness)),
        };
        self.age = 0.0;
        self.strokes = [
            (0.0, 1.0),
            (random.between(0.035, 0.07), random.between(0.2, 0.7)),
            (random.between(0.09, 0.16), random.between(0.0, 0.5)),
        ];
        self.trace_channel(strike);
    }

    /// Lays out the channel of a strike and the waves that it sends.
    fn trace_channel(&mut self, strike: Strike) {
        self.waves.clear();
        let bearing = self.random.noise() * 0.9;
        let ground = [
            strike.distance * bearing.sin(),
            strike.distance * bearing.cos(),
            0.0,
        ];
        let cloud = self.random.between(1_800.0, 3_200.0);
        let top = self.walk(&Path {
            start: ground,
            heading: [0.0, 0.0, 1.0],
            meters: cloud * 1.25,
            power: 1.0,
            crookedness: 0.75,
        });
        for _ in 0..2 + (self.random.unit() * 3.0) as usize {
            let height = self.random.between(0.3, 0.9);
            let side = turned(&mut self.random, [0.0, 0.0, -0.4], 1.0);
            let meters = self.random.between(300.0, 1_300.0);
            self.walk(&Path {
                start: std::array::from_fn(|axis| {
                    ground[axis] + (top[axis] - ground[axis]) * height
                }),
                heading: side,
                meters,
                power: 0.45,
                crookedness: 0.9,
            });
        }
        // Inside the cloud the channel runs level and far, mostly away from the listener.
        for (share, scatter) in [(1.0, 0.8), (0.6, 2.4)] {
            let angle = bearing + self.random.noise() * scatter;
            self.walk(&Path {
                start: top,
                heading: [angle.sin(), angle.cos(), 0.0],
                meters: strike.spread * share,
                power: 0.7,
                crookedness: 0.8,
            });
        }
        self.settle(strike.level);
    }

    /// Adds the waves of one channel and returns where it ends.
    fn walk(&mut self, path: &Path) -> Point {
        let random = &mut self.random;
        let mut place = path.start;
        let (mut way, mut until_turn) = (path.heading, 0.0);
        let (mut course, mut until_bend) = (way, 0.0);
        let mut vigor = 1.0;
        for _ in 0..(path.meters / Self::STEP) as usize {
            until_turn -= Self::STEP;
            if until_turn <= 0.0 {
                way = turned(random, path.heading, path.crookedness);
                until_turn = random.between_ratio(300.0, 1_800.0);
                vigor = random.between_ratio(0.1, 1.0);
                until_bend = 0.0;
            }
            until_bend -= Self::STEP;
            if until_bend <= 0.0 {
                course = turned(random, way, 0.5);
                until_bend = random.between_ratio(40.0, 300.0);
            }
            let direction = turned(random, course, 0.5);
            let step: Point = direction.map(|part| part * Self::STEP);
            place = std::array::from_fn(|axis| place[axis] + step[axis]);
            let range = length(place).max(500.0);
            // Seen end on, a piece is heard as one long, weak push instead of a short crack.
            let depth = dot(place, step).abs() / range / SPEED_OF_SOUND;
            let base = random.between_ratio(0.004, 0.011);
            let width = (base * base + depth * depth).sqrt();
            // Air makes a front softer by about a fifth of a millisecond per kilometer.
            let rise = 2.2e-7 * range;
            let bearing = (place[0] / range).clamp(-1.0, 1.0);
            let power = path.power * vigor * random.between_ratio(0.05, 1.5);
            self.waves.push(Wave {
                delay: range / SPEED_OF_SOUND,
                level: power * base / width * 1_000.0 / range,
                width,
                softness: (rise / width).clamp(0.02, 0.5),
                gains: pan_gains((bearing + random.noise() * 0.25).clamp(-1.0, 1.0) * 0.8),
            });
        }
        place
    }

    /// Orders the waves by arrival, softens the claps, and brings the loudest moment to `level`.
    fn settle(&mut self, level: f32) {
        self.waves
            .sort_unstable_by(|a, b| b.delay.total_cmp(&a.delay));
        let first = self.waves.last().map_or(0.0, |wave| wave.delay);
        self.nearest = first * SPEED_OF_SOUND;
        for wave in &mut self.waves {
            wave.delay -= first;
        }
        let loudest = loudest_moment(&mut self.waves, |_, _| ());
        loudest_moment(&mut self.waves, |wave, coming| {
            wave.level *= (1.0 + Self::CALM * coming / loudest).powf(-0.5);
        });
        self.accustom(loudest);
        let scale = level / loudest_moment(&mut self.waves, |_, _| ()).sqrt();
        for wave in &mut self.waves {
            wave.level *= scale;
        }
    }

    /// Holds back waves that are far louder than what the listener has got used to by then.
    ///
    /// A strike therefore swells from a murmur, and so does a clap after a lull.
    fn accustom(&mut self, loudest: f32) {
        let murmur = loudest * Self::MURMUR;
        let (mut moment, mut energy, mut used_to) = (0.0, 0.0_f32, 0.0_f32);
        for wave in self.waves.iter_mut().rev() {
            let passed = wave.delay - moment;
            moment = wave.delay;
            let kept = (-passed / Self::ACCUSTOM_SECONDS).exp();
            used_to = used_to * kept + energy * (1.0 - kept);
            energy *= (-passed / MOMENT_SECONDS).exp();
            let room = (murmur + Self::SURPRISE * used_to - energy).max(0.0);
            let added = wave.energy();
            let share = (room / added).min(1.0);
            wave.level *= share.sqrt();
            energy += added * share;
        }
    }

    /// Dulls the sound by the way that it traveled so far.
    fn tune_air(&mut self) {
        let nearest = self.nearest.max(1_000.0);
        let range = nearest + self.age * SPEED_OF_SOUND;
        // What arrives late also wandered through the clouds, so it loses more than its way costs.
        let edge = Self::AIR_EDGE * (3_000.0 / nearest).powf(1.2) * (nearest / range).powi(3);
        for [first, second] in &mut self.air {
            first.tune(edge * DIVISION as f32);
            second.tune(edge * 4.0 * DIVISION as f32);
        }
    }

    /// Whether nothing of the last strike can be heard any more.
    fn is_silent(&self) -> bool {
        const INAUDIBLE: f32 = 1e-11;
        let mut energies = self.echoes.iter().flat_map(|echo| echo.energy);
        self.waves.is_empty() && energies.all(|energy| energy < INAUDIBLE)
    }

    /// Writes a wave ahead, once for each stroke of the flash.
    fn write(&mut self, offset: usize, wave: &Wave) {
        let frames = ((wave.width * SLOW_RATE) as usize).clamp(8, AHEAD_FRAMES / 4);
        let scale = 1.0 / frames as f32;
        for (delay, share) in self.strokes {
            let start = self.position + offset + (delay * SLOW_RATE) as usize;
            for index in 0..frames {
                let along = (index as f32 + 0.5) * scale;
                let edge = (along.min(1.0 - along) / wave.softness).min(1.0);
                let push = (1.0 - 2.0 * along) * edge * edge * (3.0 - 2.0 * edge);
                let sound = push * wave.level * share;
                let frame = &mut self.ahead[(start + index) % AHEAD_FRAMES];
                frame[0] += sound * wave.gains[0];
                frame[1] += sound * wave.gains[1];
            }
        }
    }
}

/// Greatest mean energy of the waves over a moment, in the order from the last wave to the first.
///
/// `each` gets every wave with the mean energy of the moment that starts with it, so what it changes
/// is quieter before a clap and not after it.
fn loudest_moment(waves: &mut [Wave], each: impl Fn(&mut Wave, f32)) -> f32 {
    let (mut moment, mut energy, mut loudest) = (f32::MAX, 0.0_f32, 1e-12_f32);
    for wave in waves {
        energy *= ((wave.delay - moment) / MOMENT_SECONDS).exp();
        moment = wave.delay;
        energy += wave.energy();
        loudest = loudest.max(energy);
        each(wave, energy);
    }
    loudest
}

impl Voice for Thunder {
    fn set_pause(&mut self, seconds: f32) {
        self.pause_seconds = seconds;
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        if self.waves.is_empty() {
            self.pause_left -= BLOCK_SECONDS * strength / self.pause_seconds;
            if self.pause_left <= 0.0 {
                self.start_strike();
                let [always, mean, most] = Self::PAUSE;
                self.pause_left = always + self.random.wait(mean).min(most);
            }
        }
        if self.is_silent() {
            return;
        }
        let mut arriving = [[0.0; 2]; SLOW_FRAMES];
        while let Some(wave) = self
            .waves
            .pop_if(|wave| wave.delay < self.age + BLOCK_SECONDS)
        {
            let offset = ((wave.delay - self.age).max(0.0) * SLOW_RATE) as usize;
            let offset = offset.min(SLOW_FRAMES - 1);
            let energy = wave.level * wave.level * wave.width * SLOW_RATE;
            for (arriving, gain) in arriving[offset].iter_mut().zip(wave.gains) {
                *arriving += energy * gain * gain;
            }
            self.write(offset, &wave);
        }
        self.tune_air();
        self.age += BLOCK_SECONDS;
        for (index, arriving) in arriving.into_iter().enumerate() {
            let mut sound = std::mem::take(&mut self.ahead[self.position]);
            self.position = (self.position + 1) % AHEAD_FRAMES;
            for echo in &mut self.echoes {
                let common = self.random.noise();
                let noise = [
                    0.6 * common + 0.8 * self.random.noise(),
                    0.6 * common + 0.8 * self.random.noise(),
                ];
                let heard = echo.next(arriving, noise);
                sound[0] += heard[0];
                sound[1] += heard[1];
            }
            for (channel, sound) in sound.iter_mut().enumerate() {
                let [first, second] = &mut self.air[channel];
                let muffled = second.low(first.low(*sound));
                let [first, second] = &mut self.floor[channel];
                *sound = second.high(first.high(muffled)) * strength;
            }
            self.recent.rotate_left(1);
            self.recent[3] = sound;
            for step in 0..DIVISION {
                let shares = between_frames(step as f32 / DIVISION as f32);
                let frame = &mut block[index * DIVISION + step];
                for (share, recent) in shares.iter().zip(&self.recent) {
                    frame[0] += share * recent[0];
                    frame[1] += share * recent[1];
                }
            }
        }
    }
}

/// Shares of four neighboring frames at `along` the way from the second to the third.
///
/// This cubic curve leaves nothing audible above the slow rate.
fn between_frames(along: f32) -> [f32; 4] {
    let (one, two) = (along, along * along);
    let three = two * along;
    [
        (1.0 - 3.0 * one + 3.0 * two - three) / 6.0,
        (4.0 - 6.0 * two + 3.0 * three) / 6.0,
        (1.0 + 3.0 * one + 3.0 * two - 3.0 * three) / 6.0,
        three / 6.0,
    ]
}
