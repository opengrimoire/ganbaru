//! The murmur of a room full of people.
//!
//! Every table has one speaker at a time, made of a buzzing voice box and the four resonances of a
//! throat. The speakers string together random vowels and consonants with the rhythm and melody of
//! talk. Understandable speech is what takes attention away from work, so nothing here can form a
//! word, and no speaker stands out from the rest.

use crate::Voice;
use crate::dsp::{
    BLOCK_FRAMES, Biquad, Block, Frame, OnePole, RATE, Random, Wander, from_decibels, pan_gains,
    smoothing,
};
use crate::space::Space;

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Voices are computed at every second frame, because little of a voice across a room is above 8 kHz.
const SLOWER: usize = 2;
const SLOW_FRAMES: usize = BLOCK_FRAMES / SLOWER;
const FORMANTS: usize = 4;
/// Resonances of the throat for vowels of a deep voice, in hertz.
const VOWELS: [[f32; FORMANTS]; 10] = [
    [300.0, 2_250.0, 2_950.0, 3_600.0],
    [400.0, 1_980.0, 2_550.0, 3_550.0],
    [540.0, 1_820.0, 2_480.0, 3_500.0],
    [660.0, 1_700.0, 2_410.0, 3_450.0],
    [720.0, 1_120.0, 2_440.0, 3_400.0],
    [570.0, 860.0, 2_410.0, 3_350.0],
    [440.0, 1_020.0, 2_240.0, 3_350.0],
    [310.0, 890.0, 2_250.0, 3_300.0],
    [620.0, 1_190.0, 2_390.0, 3_400.0],
    [500.0, 1_450.0, 2_450.0, 3_450.0],
];
/// Width of each resonance in hertz.
const WIDTHS: [f32; FORMANTS] = [85.0, 110.0, 160.0, 260.0];
/// Loudness of each resonance. Neighbors have opposite signs, so that they do not cancel between.
const STRENGTHS: [f32; FORMANTS] = [1.0, -0.8, 0.52, -0.34];

/// Who is speaking at a table.
#[derive(Clone, Copy)]
struct Person {
    /// Usual pitch in hertz.
    pitch: f32,
    /// Size of the throat, which scales its resonances.
    throat: f32,
    /// Syllables per second.
    pace: f32,
    level: f32,
}

impl Person {
    fn random(random: &mut Random) -> Self {
        let deep = random.chance(0.5);
        let (low, high, throat) = if deep {
            (92.0, 138.0, 1.0)
        } else {
            (165.0, 225.0, 1.16)
        };
        Self {
            pitch: random.between_ratio(low, high),
            throat: throat * random.between(0.95, 1.05),
            pace: random.between(3.7, 5.3),
            level: random.between(0.75, 1.0),
        }
    }
}

/// How a syllable opens.
#[derive(Clone, Copy)]
enum Opening {
    /// The voice only dips, as in "ma" or "la".
    Soft,
    /// Air hisses before the vowel, as in "sa".
    Hiss,
    /// The mouth closes and bursts open, as in "ta".
    Burst,
}

/// The part of a syllable that is due, with the seconds left of it.
enum Speech {
    Opening { opening: Opening, seconds: f32 },
    Vowel { seconds: f32 },
    Silence { seconds: f32 },
}

/// A table with people who take turns.
struct Table {
    random: Random,
    people: [Person; 2],
    speaker: usize,
    speech: Speech,
    /// Syllables left in the phrase and how many it has.
    syllables: [u32; 2],
    /// Pitch, resonances, and loudness that the voice is heading for, and where they are.
    pitch: [f32; 2],
    formants: [[f32; FORMANTS]; 2],
    loudness: [f32; 2],
    hiss: [f32; 2],
    turns: f32,
    throat: [Biquad; FORMANTS],
    mouth: [OnePole; 2],
    /// Loudness of voice and hiss at the last frame.
    levels: [f32; 2],
    far: OnePole,
    gains: Frame,
}

impl Table {
    fn new(mut random: Random, position: f32, distance: f32) -> Self {
        let people = std::array::from_fn(|_| Person::random(&mut random));
        let formants = VOWELS[9];
        Self {
            speaker: 0,
            speech: Speech::Silence {
                seconds: random.between(0.0, 1.5),
            },
            syllables: [0, 1],
            pitch: [people[0].pitch; 2],
            formants: [formants; 2],
            loudness: [0.0; 2],
            hiss: [0.0; 2],
            turns: 0.0,
            throat: std::array::from_fn(|_| Biquad::default()),
            mouth: [OnePole::low_pass(7_000.0), OnePole::low_pass(13_000.0)],
            levels: [0.0; 2],
            far: OnePole::low_pass(2.0 * (8_000.0 - 4_000.0 * distance)),
            gains: pan_gains(position).map(|gain| gain * (1.0 - 0.45 * distance)),
            people,
            random,
        }
    }

    /// Moves on to the next part of the talk once the present one is over.
    fn advance(&mut self) {
        let seconds = match &mut self.speech {
            Speech::Opening { seconds, .. }
            | Speech::Vowel { seconds }
            | Speech::Silence { seconds } => {
                *seconds -= BLOCK_SECONDS;
                *seconds
            }
        };
        if seconds > 0.0 {
            return;
        }
        let person = self.people[self.speaker];
        let random = &mut self.random;
        match self.speech {
            Speech::Opening { opening, .. } => {
                let [left, count] = self.syllables;
                let along = 1.0 - left as f32 / count as f32;
                // Pitch sinks over a phrase, and some syllables are stressed.
                let stressed = random.chance(0.38);
                let accent = if stressed {
                    random.between(1.12, 1.42)
                } else {
                    random.between(0.9, 1.06)
                };
                self.pitch[1] = person.pitch * (1.12 - 0.27 * along) * accent;
                let vowel = VOWELS[random.bits() as usize % VOWELS.len()];
                // Quick talk hardly reaches its vowels: they shrink toward the neutral one.
                let reach = if stressed { 0.9 } else { 0.6 };
                self.formants[1] = std::array::from_fn(|index| {
                    let neutral = VOWELS[9][index];
                    (neutral + (vowel[index] - neutral) * reach) * person.throat
                });
                let stress = if stressed { 1.0 } else { 0.66 };
                self.loudness[1] =
                    person.level * stress * (1.0 - 0.35 * along) * random.between(0.8, 1.1);
                self.hiss[1] = 0.0;
                if matches!(opening, Opening::Burst) {
                    self.hiss[0] = 0.3 * person.level;
                }
                let length = random.between(0.45, 0.85) * if stressed { 1.25 } else { 0.9 };
                self.speech = Speech::Vowel {
                    seconds: length / person.pace,
                };
            }
            Speech::Vowel { .. } | Speech::Silence { .. } => {
                if self.syllables[0] == 0 && matches!(self.speech, Speech::Vowel { .. }) {
                    self.rest();
                    return;
                }
                if self.syllables[0] == 0 {
                    let count = 4 + random.bits() % 11;
                    self.syllables = [count, count];
                }
                self.syllables[0] -= 1;
                let kind = random.unit();
                let (opening, share, loudness) = if kind < 0.5 {
                    (Opening::Soft, random.between(0.2, 0.4), 0.28)
                } else if kind < 0.74 {
                    (Opening::Hiss, random.between(0.3, 0.5), 0.03)
                } else {
                    (Opening::Burst, random.between(0.2, 0.36), 0.0)
                };
                self.loudness[1] *= loudness;
                self.hiss[1] = if matches!(opening, Opening::Hiss) {
                    person.level * random.between(0.06, 0.2)
                } else {
                    0.0
                };
                self.speech = Speech::Opening {
                    opening,
                    seconds: share / person.pace,
                };
            }
        }
    }

    /// Ends a phrase: the same person draws breath, or somebody else at the table answers.
    fn rest(&mut self) {
        self.loudness[1] = 0.0;
        self.hiss[1] = 0.0;
        let random = &mut self.random;
        let seconds = if random.chance(0.4) {
            self.speaker = 1 - self.speaker;
            // The throat of somebody else takes over while nobody is heard.
            random.between(0.25, 0.9)
        } else if random.chance(0.12) {
            random.between(2.0, 6.0)
        } else {
            random.between(0.18, 0.7)
        };
        self.speech = Speech::Silence { seconds };
    }

    /// Adds the next frames of the table to `room`, which runs at the slow rate.
    fn render(&mut self, room: &mut [Frame; SLOW_FRAMES]) {
        self.advance();
        let quick = smoothing(BLOCK_SECONDS, 0.016);
        let slow = smoothing(BLOCK_SECONDS, 0.045);
        let [now, target] = &mut self.pitch;
        *now += slow * (*target - *now);
        let [now, target] = &mut self.formants;
        for (index, (now, target)) in now.iter_mut().zip(target.iter()).enumerate() {
            *now += smoothing(BLOCK_SECONDS, 0.028) * (*target - *now);
            // The filters count in the full rate, of which every second frame is computed.
            let frequency = *now * SLOWER as f32;
            let width = WIDTHS[index] * SLOWER as f32;
            self.throat[index].tune_band_pass(frequency, frequency / width);
        }
        self.loudness[0] += quick * (self.loudness[1] - self.loudness[0]);
        self.hiss[0] += quick * (self.hiss[1] - self.hiss[0]);
        let steps = [
            (self.loudness[0] - self.levels[0]) / SLOW_FRAMES as f32,
            (self.hiss[0] - self.levels[1]) / SLOW_FRAMES as f32,
        ];
        // No two pulses of a voice are quite the same.
        let jitter = 1.0 + 0.012 * self.random.noise();
        let step = self.pitch[0] * jitter * SLOWER as f32 / RATE;
        for frame in room {
            self.levels[0] += steps[0];
            self.levels[1] += steps[1];
            self.turns += step;
            if self.turns >= 1.0 {
                self.turns -= 1.0;
            }
            let noise = self.random.noise();
            // The flow through the voice box grows slowly and is cut off when it closes.
            let open = self.turns * (1.0 / 0.62);
            let pulse = if open < 1.0 {
                open * (2.0 - 3.0 * open) + 0.05 * noise
            } else {
                0.0
            };
            let source = pulse * self.levels[0];
            let voiced: f32 = self
                .throat
                .iter_mut()
                .zip(STRENGTHS)
                .map(|(formant, strength)| formant.process(source) * strength)
                .sum();
            let [floor, ceiling] = &mut self.mouth;
            let hiss = ceiling.low(floor.high(noise)) * self.levels[1];
            let heard = self.far.low(voiced + hiss);
            frame[0] += heard * self.gains[0];
            frame[1] += heard * self.gains[1];
        }
    }
}

/// People at the tables of a café, none of whom can be understood.
pub(crate) struct Murmur {
    tables: [Table; Murmur::TABLES],
    ease: Wander,
    last: Frame,
    walls: Space,
}

impl Murmur {
    const TABLES: usize = 13;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            tables: std::array::from_fn(|index| {
                // Tables stand all around, and none is much nearer than the others.
                let position = (index as f32 * 0.618 + 0.3).fract() * 2.0 - 1.0;
                let distance = (index as f32 + random.unit()) / Self::TABLES as f32;
                Table::new(random.fork(), position, distance)
            }),
            ease: Wander::new(random.fork(), 7.0),
            last: [0.0; 2],
            walls: Space::new(0.55, 4_200.0),
        }
    }
}

impl Voice for Murmur {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let mut slow = [[0.0; 2]; SLOW_FRAMES];
        for table in &mut self.tables {
            table.render(&mut slow);
        }
        let level = 0.62 * strength * from_decibels(1.8 * self.ease.advance());
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        for (pair, frame) in dry.as_chunks_mut::<SLOWER>().0.iter_mut().zip(&slow) {
            let frame = frame.map(|sample| sample * level);
            // Halfway between two computed frames lies the one that was left out.
            pair[0] = std::array::from_fn(|ear| (self.last[ear] + frame[ear]) * 0.5);
            pair[1] = frame;
            self.last = frame;
        }
        for (frame, sound) in block.iter_mut().zip(&dry) {
            frame[0] += sound[0] * 0.7;
            frame[1] += sound[1] * 0.7;
        }
        self.walls.process(&dry, block);
    }
}
