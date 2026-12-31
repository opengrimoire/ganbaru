//! Birds in a wood in the morning, and an owl at night.
//!
//! A bird sings through one or two whistles whose pitch glides, so a song is a line of short notes
//! that bend. The shapes follow recordings of blackbirds, tits, warblers, and tawny owls: each bird
//! keeps a small repertoire, never sings the same phrase twice in a row, and rests between phrases
//! for longer than it sings.

use crate::Voice;
use crate::dsp::{
    BLOCK_FRAMES, Block, OnePole, RATE, Random, Wander, from_decibels, pan_gains, sine, turned,
};
use crate::rests::Rest;
use crate::space::{Space, Spot};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
const FRAME_SECONDS: f32 = 1.0 / RATE;

/// One whistled note, after a rest.
#[derive(Clone, Copy)]
struct Note {
    /// Seconds of silence before it.
    rest: f32,
    seconds: f32,
    /// Pitch at its start, toward its middle, and at its end.
    pitch: [f32; 3],
    /// Shakes per second, how far they move the pitch, and how far they dip the loudness.
    shake: [f32; 3],
    level: f32,
    /// Share of the note that it takes to swell. The rest of it fades.
    swell: f32,
}

impl Note {
    const PLAIN: Self = Self {
        rest: 0.0,
        seconds: 0.1,
        pitch: [2_000.0; 3],
        shake: [0.0; 3],
        level: 1.0,
        swell: 0.3,
    };
}

/// A whistle that sings one note at a time.
struct Whistle {
    note: Note,
    /// Seconds since the rest before the note began.
    clock: f32,
    turns: f32,
    shaken: f32,
    /// Share of the octave above in the tone.
    overtone: f32,
}

impl Whistle {
    fn new(overtone: f32) -> Self {
        Self {
            note: Note {
                level: 0.0,
                ..Note::PLAIN
            },
            clock: f32::INFINITY,
            turns: 0.0,
            shaken: 0.0,
            overtone,
        }
    }

    fn sing(&mut self, note: Note) {
        self.note = note;
        self.clock = 0.0;
        self.shaken = 0.0;
    }

    fn is_done(&self) -> bool {
        self.clock >= self.note.rest + self.note.seconds
    }

    #[inline]
    fn next(&mut self) -> f32 {
        let along = (self.clock - self.note.rest) / self.note.seconds;
        self.clock += FRAME_SECONDS;
        if !(0.0..1.0).contains(&along) {
            return 0.0;
        }
        let [start, middle, end] = self.note.pitch;
        let left = 1.0 - along;
        let [rate, bend, dip] = self.note.shake;
        self.shaken = turned(self.shaken, rate * FRAME_SECONDS);
        let shake = sine(self.shaken);
        let glide = start * left * left + 2.0 * middle * left * along + end * along * along;
        self.turns = turned(self.turns, glide * (1.0 + bend * shake) * FRAME_SECONDS);
        // Half a turn of a sine in, and half a turn out, so that no note clicks.
        let swell = self.note.swell;
        let open = if along < swell {
            along / swell
        } else {
            left / (1.0 - swell)
        };
        let loudness = open * open * (3.0 - 2.0 * open) * (1.0 - dip * (0.5 + 0.5 * shake));
        let tone = sine(self.turns) + self.overtone * sine(turned(self.turns, self.turns));
        tone * loudness * self.note.level
    }
}

/// The kinds of song that make up a morning.
#[derive(Clone, Copy)]
enum Species {
    /// Slow, low flute notes, each phrase its own, some with a faint twitter at the end.
    Blackbird,
    /// Two notes that swing up and down a few times.
    Tit,
    /// A soft cascade that runs down and fades.
    Warbler,
}

impl Species {
    /// Phrases that a bird of this kind knows.
    const REPERTOIRE: usize = 7;

    /// Seconds between two phrases, and phrases between two long breaks.
    const fn habits(self) -> ([f32; 2], [f32; 2]) {
        match self {
            Self::Blackbird => ([3.4, 8.0], [5.0, 11.0]),
            Self::Tit => ([9.0, 21.0], [3.0, 6.0]),
            Self::Warbler => ([11.0, 24.0], [3.0, 7.0]),
        }
    }

    fn compose(self, random: &mut Random) -> Vec<Note> {
        match self {
            Self::Blackbird => Self::flute(random),
            Self::Tit => Self::swing(random),
            Self::Warbler => Self::cascade(random),
        }
    }

    fn flute(random: &mut Random) -> Vec<Note> {
        let count = 3 + random.bits() as usize % 4;
        let mut phrase = Vec::with_capacity(count + 6);
        let mut pitch = random.between_ratio(1_850.0, 2_500.0);
        for index in 0..count {
            // Steps between a tone and a fifth, turning back before the edges of the range.
            let step = random.between_ratio(1.09, 1.42);
            let rises = if pitch > 2_350.0 {
                false
            } else {
                pitch < 1_850.0 || random.chance(0.5)
            };
            pitch = if rises { pitch * step } else { pitch / step }.clamp(1_620.0, 2_780.0);
            let seconds = random.between(0.11, 0.34);
            let bend = random.between(0.86, 1.2);
            let slide = random.between(0.76, 1.1);
            let shaken = random.chance(0.35);
            phrase.push(Note {
                rest: if index == 0 {
                    0.0
                } else {
                    random.between(0.02, 0.16)
                },
                seconds,
                pitch: [pitch, pitch * bend, pitch * slide],
                shake: if shaken {
                    [
                        random.between(18.0, 30.0),
                        random.between(0.01, 0.035),
                        0.55,
                    ]
                } else {
                    [random.between(7.0, 14.0), 0.004, 0.15]
                },
                level: random.between(0.6, 1.0),
                swell: random.between(0.22, 0.5),
            });
        }
        if random.chance(0.45) {
            let mut high = random.between_ratio(3_300.0, 4_300.0);
            for _ in 0..3 + random.bits() % 4 {
                high *= random.between_ratio(0.84, 1.17);
                high = high.clamp(3_000.0, 4_900.0);
                phrase.push(Note {
                    rest: random.between(0.015, 0.07),
                    seconds: random.between(0.035, 0.09),
                    pitch: [high, high * random.between(0.9, 1.15), high * 0.95],
                    level: random.between(0.05, 0.13),
                    ..Note::PLAIN
                });
            }
        }
        phrase
    }

    fn swing(random: &mut Random) -> Vec<Note> {
        let low = random.between_ratio(2_900.0, 3_300.0);
        let high = low * random.between(1.2, 1.32);
        let (short, long) = (random.between(0.07, 0.1), random.between(0.11, 0.16));
        (0..3 + random.bits() % 4)
            .flat_map(|index| {
                let level = if index == 0 { 0.7 } else { 1.0 };
                [
                    Note {
                        rest: if index == 0 { 0.0 } else { 0.07 },
                        seconds: short,
                        pitch: [high * 0.98, high * 1.01, high],
                        level: 0.75 * level,
                        ..Note::PLAIN
                    },
                    Note {
                        rest: 0.05,
                        seconds: long,
                        pitch: [low * 1.02, low, low * 0.99],
                        level,
                        ..Note::PLAIN
                    },
                ]
            })
            .collect()
    }

    fn cascade(random: &mut Random) -> Vec<Note> {
        let count = 11 + random.bits() as usize % 6;
        let top = random.between_ratio(3_900.0, 4_500.0);
        let bottom = random.between_ratio(2_250.0, 2_700.0);
        (0..count)
            .map(|index| {
                let along = index as f32 / (count - 1) as f32;
                let pitch = top * (bottom / top).powf(along) * random.between(0.95, 1.05);
                Note {
                    rest: random.between(0.03, 0.055) + 0.03 * along,
                    seconds: 0.07 + 0.09 * along,
                    pitch: [
                        pitch * 1.12,
                        pitch * 0.97,
                        pitch * random.between(0.93, 1.05),
                    ],
                    // It opens quickly and dies away at the end.
                    level: (0.35 + 2.2 * along).min(1.0) * (1.0 - 0.75 * along * along),
                    ..Note::PLAIN
                }
            })
            .collect()
    }
}

/// What a bird is doing.
enum Song {
    /// Singing a phrase of its repertoire. `next` is the note that follows the sounding one.
    Singing {
        phrase: usize,
        next: usize,
    },
    Resting {
        seconds: f32,
    },
}

/// One bird on its branch.
struct Bird {
    species: Species,
    random: Random,
    repertoire: [Vec<Note>; Species::REPERTOIRE],
    song: Song,
    last_phrase: usize,
    /// Phrases left until a long break.
    phrases: u32,
    /// How much this phrase is sung higher and faster than usual.
    mood: f32,
    whistle: Whistle,
    air: OnePole,
    spot: Spot,
    level: f32,
    /// Share of the sound that arrives by way of the trees.
    echo: f32,
}

impl Bird {
    const LONG_BREAK_SECONDS: [f32; 2] = [9.0, 26.0];

    /// `distance` is 0 for a bird that is near and 1 for one that is far.
    fn new(mut random: Random, species: Species, position: f32, distance: f32, level: f32) -> Self {
        let (_, [fewest, most]) = species.habits();
        Self {
            repertoire: std::array::from_fn(|_| species.compose(&mut random)),
            song: Song::Resting {
                seconds: random.between(0.2, 1.0 + 9.0 * distance),
            },
            last_phrase: 0,
            phrases: random.between(fewest, most) as u32,
            mood: 1.0,
            whistle: Whistle::new(0.05),
            air: OnePole::low_pass(9_000.0 - 5_500.0 * distance),
            spot: Spot::at(position),
            level,
            echo: 0.10 + 0.42 * distance,
            species,
            random,
        }
    }

    /// Moves the song on once the sounding note is over.
    fn advance(&mut self, strength: f32) {
        match &mut self.song {
            Song::Resting { seconds } => {
                // Birds sing more often as the morning swells.
                *seconds -= BLOCK_SECONDS * strength.sqrt();
                if *seconds <= 0.0 {
                    let others = Species::REPERTOIRE - 1;
                    let step = 1 + self.random.bits() as usize % others;
                    let phrase = (self.last_phrase + step) % Species::REPERTOIRE;
                    self.last_phrase = phrase;
                    self.mood = self.random.between(0.975, 1.025);
                    self.song = Song::Singing { phrase, next: 0 };
                }
            }
            Song::Singing { phrase, next } => {
                if !self.whistle.is_done() {
                    return;
                }
                if let Some(note) = self.repertoire[*phrase].get(*next) {
                    *next += 1;
                    let mut note = *note;
                    note.pitch = note.pitch.map(|pitch| pitch * self.mood);
                    note.rest /= self.mood;
                    note.level *= self.random.between(0.85, 1.0);
                    self.whistle.sing(note);
                    return;
                }
                let ([shortest, longest], [fewest, most]) = self.species.habits();
                let seconds = if self.phrases == 0 {
                    self.phrases = self.random.between(fewest, most) as u32;
                    let [shortest, longest] = Self::LONG_BREAK_SECONDS;
                    self.random.between(shortest, longest)
                } else {
                    self.phrases -= 1;
                    self.random.between(shortest, longest)
                };
                self.song = Song::Resting { seconds };
            }
        }
    }

    fn render(&mut self, near: &mut Block, wood: &mut Block, strength: f32) {
        self.advance(strength);
        for (direct, echoed) in near.iter_mut().zip(wood) {
            let sample = self.air.low(self.whistle.next()) * self.level * strength;
            let heard = self.spot.hear(sample);
            for ear in 0..2 {
                direct[ear] += heard[ear];
                echoed[ear] += heard[ear] * self.echo;
            }
        }
    }
}

/// Birds too far to follow, whose short calls only reach the listener through the trees.
struct Twitter {
    random: Random,
    whistles: [(Whistle, [f32; 2]); 3],
    bustle: Wander,
}

impl Twitter {
    fn new(mut random: Random) -> Self {
        Self {
            whistles: std::array::from_fn(|_| (Whistle::new(0.0), [0.0; 2])),
            bustle: Wander::new(random.fork(), 4.0),
            random,
        }
    }

    fn render(&mut self, wood: &mut Block, strength: f32) {
        let random = &mut self.random;
        let bustle = strength * from_decibels(6.0 * self.bustle.advance());
        for (whistle, gains) in &mut self.whistles {
            if whistle.is_done() {
                let pitch = random.between_ratio(2_500.0, 4_600.0);
                whistle.sing(Note {
                    rest: random.wait(1.3),
                    seconds: random.between(0.05, 0.16),
                    pitch: [
                        pitch,
                        pitch * random.between(0.85, 1.18),
                        pitch * random.between(0.85, 1.12),
                    ],
                    shake: [random.between(15.0, 45.0), 0.02, 0.4],
                    level: 0.02 * random.unit(),
                    swell: 0.4,
                });
                *gains = pan_gains(random.noise());
            }
            for frame in wood.iter_mut() {
                let sample = whistle.next() * bustle;
                frame[0] += sample * gains[0];
                frame[1] += sample * gains[1];
            }
        }
    }
}

/// A few birds that sing in turn, near and far, and the wood that answers.
pub(crate) struct Birds {
    birds: [Bird; 5],
    twitter: Twitter,
    wood: Space,
}

impl Birds {
    pub(crate) fn new(mut random: Random) -> Self {
        let mut bird = |species, position, distance, level| {
            Bird::new(random.fork(), species, position, distance, level)
        };
        Self {
            birds: [
                bird(Species::Blackbird, -0.45, 0.25, 0.085),
                bird(Species::Blackbird, 0.8, 0.75, 0.034),
                bird(Species::Warbler, 0.4, 0.5, 0.036),
                bird(Species::Warbler, -0.85, 0.9, 0.018),
                bird(Species::Tit, 0.1, 0.8, 0.017),
            ],
            twitter: Twitter::new(random.fork()),
            wood: Space::new(1.2, 3_000.0),
        }
    }
}

impl Voice for Birds {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let mut wood = [[0.0; 2]; BLOCK_FRAMES];
        for bird in &mut self.birds {
            bird.render(block, &mut wood, strength);
        }
        self.twitter.render(&mut wood, strength);
        self.wood.process(&wood, block);
    }
}

/// A tawny owl somewhere in the trees.
///
/// Its call has two parts: a long hoot, and after a silence a short note with a long, trembling one.
pub(crate) struct Owl {
    random: Random,
    rest: Rest,
    /// The notes of the call that is under way, last one first.
    call: Vec<Note>,
    whistle: Whistle,
    air: OnePole,
    spot: Spot,
    wood: Space,
}

impl Owl {
    const LEVEL: f32 = 0.10;

    pub(crate) fn new(mut random: Random) -> Self {
        Self {
            rest: Rest::new(&mut random),
            call: Vec::with_capacity(3),
            whistle: Whistle::new(0.03),
            air: OnePole::low_pass(1_600.0),
            spot: Spot::at(0.0),
            wood: Space::new(2.4, 1_900.0),
            random,
        }
    }

    fn begin_call(&mut self) {
        let random = &mut self.random;
        self.spot = Spot::at(random.between(-0.8, 0.8));
        let pitch = random.between(735.0, 790.0);
        let level = Self::LEVEL * random.between_ratio(0.6, 1.0);
        let answer = [
            Note {
                rest: random.between(2.4, 4.2),
                seconds: 0.16,
                pitch: [pitch * 0.94, pitch * 0.95, pitch * 0.92],
                level: level * 0.45,
                ..Note::PLAIN
            },
            Note {
                rest: random.between(0.45, 0.65),
                seconds: random.between(1.35, 1.65),
                pitch: [pitch * 0.98, pitch * 1.03, pitch * 0.90],
                // The tremble that makes it sound like an owl and not like a flute.
                shake: [random.between(12.5, 14.5), 0.006, 0.75],
                level,
                swell: 0.35,
            },
        ];
        self.call.clear();
        self.call.extend(answer.into_iter().rev());
        self.whistle.sing(Note {
            rest: 0.0,
            seconds: random.between(0.95, 1.2),
            pitch: [pitch * 0.97, pitch * 1.06, pitch * 0.87],
            shake: [5.0, 0.002, 0.08],
            level,
            swell: 0.3,
        });
    }
}

impl Voice for Owl {
    fn set_pause(&mut self, seconds: f32) {
        self.rest.set_usual(seconds);
    }

    fn render(&mut self, block: &mut Block, strength: f32) {
        if self.whistle.is_done() {
            if let Some(note) = self.call.pop() {
                self.whistle.sing(note);
            } else if self.rest.is_over(&mut self.random, strength) {
                self.begin_call();
            }
        }
        let mut wood = [[0.0; 2]; BLOCK_FRAMES];
        for (frame, echoed) in block.iter_mut().zip(&mut wood) {
            let heard = self.spot.hear(self.air.low(self.whistle.next()) * strength);
            for ear in 0..2 {
                frame[ear] += heard[ear];
                echoed[ear] = heard[ear] * 0.7;
            }
        }
        self.wood.process(&wood, block);
    }
}
