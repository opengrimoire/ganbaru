//! People who talk a few tables away.
//!
//! What they say has the sounds, the rhythm, and the melody of talk, but no words: understandable
//! speech is what takes attention away from work. The room swallows the rest of what could stand
//! out, so what is left is the company of a quiet café.

use crate::Voice;
use crate::dsp::{BLOCK_FRAMES, Block, Frame, OnePole, RATE, Random, pan_gains};
use crate::space::Space;
use crate::speech::{Mouth, Person, Phone, Phrase, SLOW_FRAMES, SLOWER, Segment, phones as say};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Loudness of everything in the room that nobody could point at.
const AIR: f32 = 0.03;
/// Loudness of the talk, and the share of it that arrives without the echo of the room.
const TALK: f32 = 0.12;
const DIRECT: f32 = 0.35;

/// Speech sounds that open or close a syllable, with how often they do.
type Choice = (f32, &'static [Phone]);

const STRONG_ONSETS: [Choice; 25] = [
    (6.0, &[]),
    (6.0, &[say::H]),
    (8.0, &[say::W]),
    (6.0, &[say::M]),
    (6.0, &[say::N]),
    (6.0, &[say::L]),
    (5.0, &[say::R]),
    (4.0, &[say::Y]),
    (6.0, &[say::DH]),
    (6.0, &say::B),
    (6.0, &say::D),
    (5.0, &say::G),
    (6.0, &say::T),
    (6.0, &say::K),
    (4.0, &say::P),
    (5.0, &[say::S]),
    (1.5, &[say::SH]),
    (4.0, &[say::F]),
    (2.0, &[say::V]),
    (2.0, &[say::TH]),
    (1.0, &say::CH),
    (1.5, &[say::P[0], say::P[1], say::R]),
    (1.5, &[say::G[0], say::G[1], say::R]),
    (1.0, &[say::F, say::R]),
    (1.5, &[say::S, say::T[0], say::T[1]]),
];
const WEAK_ONSETS: [Choice; 15] = [
    (6.0, &[]),
    (9.0, &[say::DH]),
    (4.0, &[say::T[0], say::T[1]]),
    (5.0, &say::D),
    (6.0, &[say::N]),
    (5.0, &[say::L]),
    (4.0, &[say::M]),
    (4.0, &[say::W]),
    (4.0, &[say::R]),
    (2.5, &[say::S]),
    (3.0, &say::B),
    (2.0, &[say::V]),
    (2.0, &[say::K[0], say::K[1]]),
    (3.0, &[say::Y]),
    (2.0, &[say::H]),
];
const CODAS: [Choice; 14] = [
    (40.0, &[]),
    (13.0, &[say::N]),
    (7.0, &[say::T[0]]),
    (5.0, &[say::S]),
    (6.0, &[say::Z]),
    (6.0, &[say::L]),
    (5.0, &[say::R]),
    (4.0, &[say::K[0], say::K[1]]),
    (5.0, &[say::M]),
    (4.0, &[say::D[0]]),
    (4.0, &[say::NG]),
    (2.5, &[say::V]),
    (2.0, &[say::N, say::D[0]]),
    (1.5, &[say::S, say::T[0]]),
];
const STRONG_VOWELS: [Choice; 14] = [
    (8.0, &[say::IY]),
    (9.0, &[say::IH]),
    (9.0, &[say::EH]),
    (7.0, &[say::AE]),
    (6.0, &[say::AA]),
    (5.0, &[say::AO]),
    (3.0, &[say::UH]),
    (5.0, &[say::UW]),
    (9.0, &[say::AH]),
    (3.0, &[say::ER]),
    (6.0, &say::EY),
    (9.0, &say::AY),
    (7.0, &say::OW),
    (3.0, &say::AW),
];
const WEAK_VOWELS: [Choice; 6] = [
    (20.0, &[say::AX]),
    (9.0, &[say::IH]),
    (4.0, &[say::ER]),
    (5.0, &[say::IY]),
    (3.0, &[say::UW]),
    (3.0, &[say::OW[0]]),
];

fn pick(random: &mut Random, choices: &[Choice]) -> &'static [Phone] {
    let all: f32 = choices.iter().map(|(often, _)| often).sum();
    let mut left = random.unit() * all;
    for (often, sounds) in choices {
        left -= often;
        if left <= 0.0 {
            return sounds;
        }
    }
    choices[0].1
}

impl Person {
    fn random(random: &mut Random, deep: bool) -> Self {
        let (low, high, throat, open) = if deep {
            (76.0, 104.0, 1.0, 0.58)
        } else {
            (142.0, 172.0, 1.16, 0.66)
        };
        Self {
            pitch: random.between_ratio(low, high),
            throat: throat * random.between(0.95, 1.05),
            lively: random.between(0.75, 1.35),
            pace: random.between(0.98, 1.22),
            open: open * random.between(0.94, 1.06),
            soft: random.between(3_200.0, 5_600.0),
            breath: random.between(0.03, 0.07),
        }
    }
}

/// How a phrase ends.
#[derive(Clone, Copy, PartialEq)]
enum End {
    Falls,
    GoesOn,
    Asks,
}

/// Adds a syllable that lasts `stretch` times as long as usual, with a pitch that `accent` raises.
fn syllable(
    phrase: &mut Phrase,
    random: &mut Random,
    person: &Person,
    strong: bool,
    accent: f32,
    level: f32,
    stretch: f32,
) {
    let onset = pick(random, if strong { &STRONG_ONSETS } else { &WEAK_ONSETS });
    let vowel = pick(random, if strong { &STRONG_VOWELS } else { &WEAK_VOWELS });
    let coda: &[Phone] = if strong || random.chance(0.35) {
        pick(random, &CODAS)
    } else {
        &[]
    };
    let quick = if strong { 1.0 } else { 0.82 };
    for sound in onset {
        let mut segment = Segment::new(*sound);
        segment.seconds *= quick * random.between(0.85, 1.15) / person.pace;
        segment.level = level;
        segment.accent = accent * 0.5;
        phrase.push(segment);
    }
    let length = if strong {
        random.between(1.05, 1.4)
    } else {
        random.between(0.65, 0.95)
    };
    for sound in vowel {
        let mut segment = Segment::new(*sound);
        segment.seconds *= length * stretch / person.pace;
        segment.level = level;
        segment.accent = accent;
        phrase.push(segment);
    }
    for sound in coda {
        let mut segment = Segment::new(*sound);
        segment.seconds *=
            quick * random.between(0.75, 1.05) * (1.0 + (stretch - 1.0) * 0.5) / person.pace;
        segment.level = level * 0.85;
        segment.accent = accent * 0.6;
        phrase.push(segment);
    }
}

/// Thinks of a phrase of `beats` stressed syllables.
fn think(phrase: &mut Phrase, random: &mut Random, person: &Person, beats: u32, end: End) {
    phrase.clear();
    for _ in 0..random.bits() % 3 {
        syllable(phrase, random, person, false, 0.0, 0.6, 1.0);
    }
    for beat in 0..beats {
        let last = beat + 1 == beats;
        let along = beat as f32 / beats as f32;
        let level = (1.0 - 0.3 * along) * random.between(0.85, 1.05);
        // The last beat carries the point of the phrase; those before it come and go.
        let accent = if last {
            random.between(0.22, 0.45)
        } else if random.chance(0.65) {
            random.between(0.12, 0.38)
        } else {
            0.02
        };
        let weak = if last {
            random.bits() % 2
        } else {
            [0, 1, 1, 2, 2, 3][random.bits() as usize % 6]
        };
        syllable(
            phrase,
            random,
            person,
            true,
            if last && end == End::Asks {
                0.02
            } else {
                accent
            },
            level,
            if last && weak == 0 { 1.45 } else { 1.0 },
        );
        for index in 0..weak {
            let closing = last && index + 1 == weak;
            let tail = if closing {
                match end {
                    End::Falls => -0.16,
                    End::GoesOn => 0.16,
                    End::Asks => 0.55,
                }
            } else {
                0.0
            };
            syllable(
                phrase,
                random,
                person,
                false,
                tail,
                level * 0.68,
                if closing { 1.5 } else { 1.0 },
            );
        }
    }
    let count = phrase.len();
    // Voices give way at the very end of what they say.
    for (index, segment) in phrase.segments_mut().iter_mut().enumerate() {
        let left = (count - index) as f32;
        if left < 4.0 {
            segment.level *= 0.55 + 0.11 * left;
        }
    }
}

/// Two people at one table who take turns.
struct Table {
    random: Random,
    people: [Person; 2],
    speaker: usize,
    /// Phrases left in this turn, and turns left until the table falls silent for a while.
    phrases: u32,
    turns: u32,
    wait: f32,
    phrase: Phrase,
    mouth: Mouth,
    far: [OnePole; 2],
    gains: Frame,
}

impl Table {
    fn new(mut random: Random, position: f32, distance: f32, first: f32) -> Self {
        let deep = random.chance(0.5);
        let same = random.chance(0.4);
        let people = [
            Person::random(&mut random, deep),
            Person::random(&mut random, deep == same),
        ];
        let edge = SLOWER as f32 * (7_500.0 - 3_500.0 * distance);
        Self {
            mouth: Mouth::new(random.fork(), people[0]),
            speaker: 0,
            phrases: 2,
            turns: 4 + random.bits() % 8,
            wait: first,
            phrase: Phrase::new(),
            far: [OnePole::low_pass(edge), OnePole::low_pass(edge * 1.5)],
            gains: pan_gains(position).map(|gain| gain * (1.0 - 0.55 * distance)),
            people,
            random,
        }
    }

    /// Decides what comes after a phrase.
    fn go_on(&mut self) {
        let random = &mut self.random;
        if self.phrases == 0 {
            self.speaker = 1 - self.speaker;
            self.mouth.become_person(self.people[self.speaker]);
            // Most turns are short; now and then somebody tells a story.
            self.phrases = if random.chance(0.25) {
                3 + random.bits() % 4
            } else {
                1 + random.bits() % 2
            };
            self.turns = self.turns.saturating_sub(1);
        }
        self.phrases -= 1;
        let end = if self.phrases > 0 && random.chance(0.6) {
            End::GoesOn
        } else if random.chance(0.22) {
            End::Asks
        } else {
            End::Falls
        };
        let beats = if random.chance(0.2) {
            1
        } else {
            2 + random.bits() % 4
        };
        think(
            &mut self.phrase,
            random,
            &self.people[self.speaker],
            beats,
            end,
        );
        self.mouth.begin(random.between(0.7, 1.4));
    }

    fn render(&mut self, room: &mut [Frame; SLOW_FRAMES]) {
        if self.mouth.is_silent(&self.phrase) {
            self.wait -= BLOCK_SECONDS;
            if self.wait <= 0.0 {
                self.go_on();
                let random = &mut self.random;
                // How long it is quiet after the phrase that starts now.
                self.wait = if self.phrases > 0 {
                    random.between(0.15, 0.8)
                } else if self.turns == 0 {
                    self.turns = 3 + random.bits() % 10;
                    random.between(6.0, 22.0)
                } else {
                    random.between(0.08, 0.9)
                };
            }
        }
        let mut sound = [0.0; SLOW_FRAMES];
        self.mouth.render(&self.phrase, &mut sound);
        for (frame, sample) in room.iter_mut().zip(sound) {
            let [first, second] = &mut self.far;
            let heard = second.low(first.low(sample));
            frame[0] += heard * self.gains[0];
            frame[1] += heard * self.gains[1];
        }
    }
}

/// The talk at a few tables of a small café.
pub(crate) struct Conversation {
    tables: [Table; Conversation::TABLES],
    last: Frame,
    air: [[OnePole; 2]; 2],
    random: Random,
    room: Space,
}

impl Conversation {
    const TABLES: usize = 6;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            tables: std::array::from_fn(|index| {
                let position = [-0.55, 0.6, 0.1, -0.85, 0.9, -0.2][index];
                let distance = [0.25, 0.4, 0.55, 0.7, 0.85, 1.0][index];
                let first = index as f32 * random.between(1.0, 4.0) + 0.3;
                Table::new(random.fork(), position, distance, first)
            }),
            last: [0.0; 2],
            air: std::array::from_fn(|_| [OnePole::low_pass(1_000.0), OnePole::low_pass(160.0)]),
            random: random.fork(),
            room: Space::new(0.5, 5_000.0),
        }
    }
}

impl Voice for Conversation {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let mut slow = [[0.0; 2]; SLOW_FRAMES];
        for table in &mut self.tables {
            table.render(&mut slow);
        }
        let level = TALK * strength;
        let mut dry = [[0.0; 2]; BLOCK_FRAMES];
        for (pair, frame) in dry.as_chunks_mut::<SLOWER>().0.iter_mut().zip(&slow) {
            let frame = frame.map(|sample| sample * level);
            // Halfway between two computed frames lies the one that was left out.
            pair[0] = std::array::from_fn(|ear| (self.last[ear] + frame[ear]) * 0.5);
            pair[1] = frame;
            self.last = frame;
        }
        for (frame, sound) in block.iter_mut().zip(&mut dry) {
            for ear in 0..2 {
                let [dull, deep] = &mut self.air[ear];
                frame[ear] +=
                    sound[ear] * DIRECT + deep.high(dull.low(self.random.noise())) * AIR * strength;
            }
        }
        self.room.process(&dry, block);
    }
}
