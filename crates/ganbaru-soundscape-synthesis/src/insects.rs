//! Crickets on a warm night.
//!
//! Tree crickets sing the mellow, lower chirp that people know from films, near 2.8 kHz. Field
//! crickets sing higher, near 4.5 kHz, in chirps of three or four strokes of the wing. Behind the
//! few that are near, a meadow full of others melts into one shimmer.

use std::f32::consts::PI;

use crate::Voice;
use crate::dsp::{
    BLOCK_FRAMES, Block, Frame, RATE, Random, Wander, from_decibels, pan_gains, sine, turned,
};
use crate::lanes::{LANES, Lanes};
use crate::space::{Space, Spot};

/// How one kind of cricket sings.
struct Species {
    /// Pitch range of its members.
    pitch: [f32; 2],
    /// Share of the pitch that is lost from the start to the end of a stroke.
    droop: f32,
    /// Seconds from one stroke to the next, and the share of them that sounds.
    stroke: f32,
    sounding: f32,
    /// Strokes of a chirp. A rest of one stroke stands between the groups.
    groups: &'static [u32],
    /// Seconds from one chirp to the next.
    chirp: f32,
}

const TREE_CRICKET: Species = Species {
    pitch: [2_620.0, 2_980.0],
    droop: 0.012,
    stroke: 0.0215,
    sounding: 0.68,
    groups: &[2, 3, 3],
    chirp: 0.47,
};
const FIELD_CRICKET: Species = Species {
    pitch: [4_250.0, 4_650.0],
    droop: 0.025,
    stroke: 0.036,
    sounding: 0.6,
    groups: &[3],
    chirp: 0.42,
};

impl Species {
    /// Strokes of a chirp with the rests between its groups.
    fn strokes(&self) -> u32 {
        self.groups.iter().sum::<u32>() + self.groups.len() as u32 - 1
    }

    /// Whether the wing closes in this stroke, or rests between two groups.
    fn sings(&self, stroke: u32) -> bool {
        let mut end = 0;
        for group in self.groups {
            end += group;
            if stroke < end {
                return true;
            }
            if stroke == end {
                return false;
            }
            end += 1;
        }
        false
    }
}

/// What a cricket is doing.
enum Song {
    /// Chirping. `clock` is the time in seconds since the chirp began, and `chirps` how many follow.
    Chirping {
        clock: f32,
        period: f32,
        chirps: u32,
    },
    Resting {
        seconds: f32,
    },
}

/// One cricket that is close enough to be heard on its own.
struct Cricket {
    species: &'static Species,
    random: Random,
    song: Song,
    pitch: f32,
    turns: f32,
    level: f32,
    spot: Spot,
}

impl Cricket {
    const CHIRPS: [f32; 2] = [14.0, 60.0];
    const REST_SECONDS: [f32; 2] = [1.5, 9.0];

    fn new(mut random: Random, species: &'static Species, position: f32, level: f32) -> Self {
        Self {
            pitch: random.between(species.pitch[0], species.pitch[1]),
            song: Song::Resting {
                seconds: random.between(0.0, 3.0),
            },
            species,
            random,
            turns: 0.0,
            level,
            spot: Spot::at(position),
        }
    }

    /// The loudness of the wing at `clock` seconds into a chirp, and how far its stroke has come.
    #[inline]
    fn wing(&self, clock: f32) -> Option<(f32, f32)> {
        let strokes = clock / self.species.stroke;
        let stroke = strokes as u32;
        let count = self.species.strokes();
        let along = strokes.fract() / self.species.sounding;
        if stroke >= count || along >= 1.0 || !self.species.sings(stroke) {
            return None;
        }
        // A chirp begins softly and opens up over its first strokes.
        let opening = 0.45 + 0.55 * ((stroke + 1) as f32 / count as f32).sqrt();
        let swell = (PI * along).sin();
        Some((opening * swell * swell, along))
    }

    fn next(&mut self) -> f32 {
        const STEP: f32 = 1.0 / RATE;
        let clock = match &mut self.song {
            Song::Resting { seconds } => {
                *seconds -= STEP;
                if *seconds <= 0.0 {
                    let [fewest, most] = Self::CHIRPS;
                    self.song = Song::Chirping {
                        clock: 0.0,
                        period: self.species.chirp,
                        chirps: self.random.between(fewest, most) as u32,
                    };
                }
                return 0.0;
            }
            Song::Chirping {
                clock,
                period,
                chirps,
            } => {
                *clock += STEP;
                if *clock >= *period {
                    if *chirps == 0 {
                        let [shortest, longest] = Self::REST_SECONDS;
                        self.song = Song::Resting {
                            seconds: self.random.between(shortest, longest),
                        };
                        return 0.0;
                    }
                    *chirps -= 1;
                    *clock = 0.0;
                    *period = self.species.chirp * self.random.between_ratio(0.94, 1.09);
                }
                *clock
            }
        };
        let Some((loudness, along)) = self.wing(clock) else {
            return 0.0;
        };
        let pitch = self.pitch * (1.0 - self.species.droop * along);
        self.turns = turned(self.turns, pitch * STEP);
        // The second overtone gives the wing its slight rasp.
        (sine(self.turns) + 0.07 * sine(turned(self.turns, self.turns))) * loudness * self.level
    }
}

/// Eight of the many crickets that are too far to follow: pulsing tones that come and go.
struct FarCrickets {
    turns: Lanes,
    steps: Lanes,
    pulses: Lanes,
    pulse_steps: Lanes,
    levels: Lanes,
    presence: [Wander; LANES],
    gains: [Lanes; 2],
}

impl FarCrickets {
    fn new(random: &mut Random) -> Self {
        let mut lanes = |draw: fn(&mut Random) -> f32| Lanes(std::array::from_fn(|_| draw(random)));
        let turns = lanes(Random::unit);
        // Most of the meadow sings around the pitch of field crickets, and some a good deal lower.
        let steps = lanes(|random| {
            let [lowest, highest] = if random.chance(0.4) {
                [2_700.0, 3_300.0]
            } else {
                [4_000.0, 4_900.0]
            };
            random.between(lowest, highest) / RATE
        });
        let pulses = lanes(Random::unit);
        let pulse_steps = lanes(|random| random.between(24.0, 52.0) / RATE);
        let places: [Frame; LANES] = std::array::from_fn(|_| pan_gains(random.noise()));
        Self {
            turns,
            steps,
            pulses,
            pulse_steps,
            levels: Lanes::default(),
            presence: std::array::from_fn(|_| {
                let mean_hold = random.between(3.0, 9.0);
                Wander::new(random.fork(), mean_hold)
            }),
            gains: std::array::from_fn(|ear| Lanes(places.map(|gains| gains[ear]))),
        }
    }

    fn render(&mut self, block: &mut Block, level: f32) {
        // A square law keeps a few of them clearly forward at any time.
        let targets = Lanes(std::array::from_fn(|lane| {
            let presence = (0.5 + 0.8 * self.presence[lane].advance()).clamp(0.0, 1.0);
            level * presence * presence
        }));
        let steps = (targets - self.levels) * Lanes::all(1.0 / BLOCK_FRAMES as f32);
        let half = Lanes::all(0.5);
        for frame in block {
            self.levels = self.levels + steps;
            self.turns = turned_lanes(self.turns, self.steps);
            self.pulses = turned_lanes(self.pulses, self.pulse_steps);
            let beats = half + half * sine_lanes(self.pulses);
            let samples = sine_lanes(self.turns) * beats * beats * self.levels;
            frame[0] += (samples * self.gains[0]).sum();
            frame[1] += (samples * self.gains[1]).sum();
        }
    }
}

/// [`turned`] for every lane, with steps below one turn.
#[inline(always)]
fn turned_lanes(turns: Lanes, steps: Lanes) -> Lanes {
    Lanes(
        (turns + steps)
            .0
            .map(|turns| if turns >= 1.0 { turns - 1.0 } else { turns }),
    )
}

/// [`sine`] for every lane.
#[inline(always)]
fn sine_lanes(turns: Lanes) -> Lanes {
    Lanes(turns.0.map(sine))
}

/// A meadow of crickets with a few of them close by.
pub(crate) struct Crickets {
    near: [Cricket; 3],
    far: [FarCrickets; 2],
    breath: Wander,
    night: Space,
}

impl Crickets {
    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            near: [
                Cricket::new(random.fork(), &TREE_CRICKET, -0.55, 0.060),
                Cricket::new(random.fork(), &TREE_CRICKET, 0.7, 0.034),
                Cricket::new(random.fork(), &FIELD_CRICKET, 0.2, 0.017),
            ],
            far: std::array::from_fn(|_| FarCrickets::new(&mut random)),
            breath: Wander::new(random.fork(), 6.0),
            night: Space::new(1.1, 5_000.0),
        }
    }
}

impl Voice for Crickets {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        for frame in &mut dry {
            for cricket in &mut self.near {
                let sample = cricket.next();
                let heard = cricket.spot.hear(sample);
                frame[0] += heard[0] * strength;
                frame[1] += heard[1] * strength;
            }
        }
        let far = 0.011 * strength * from_decibels(2.5 * self.breath.advance());
        for crickets in &mut self.far {
            crickets.render(&mut dry, far);
        }
        for (frame, sound) in block.iter_mut().zip(&dry) {
            frame[0] += sound[0];
            frame[1] += sound[1];
        }
        for frame in &mut dry {
            *frame = frame.map(|sample| sample * 0.35);
        }
        self.night.process(&dry, block);
    }
}
