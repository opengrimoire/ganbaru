//! A voice that strings speech sounds together the way a mouth does.
//!
//! The voice box gives off pulses, breath, and hiss, and a throat of five resonances in a row colors
//! them (Klatt, "Software for a cascade/parallel formant synthesizer"). Every speech sound has a
//! place that the resonances head for, and the more a sound shuts the mouth, the more it bends its
//! neighbors (Holmes, Mattingly and Shearme, "Speech synthesis by rule"). Pitch follows phrases and
//! accents through two slow filters, as the muscles of the voice box do (Fujisaki).

use std::f32::consts::{PI, TAU};

use crate::dsp::{BLOCK_FRAMES, RATE, Random, smoothing};

/// Speech is computed at every second frame, because a voice across a room has little above 8 kHz.
pub(crate) const SLOWER: usize = 2;
pub(crate) const SLOW_FRAMES: usize = BLOCK_FRAMES / SLOWER;
const SLOW_RATE: f32 = RATE / SLOWER as f32;
const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;

/// How slowly the pitch follows a new phrase and a new accent.
const PHRASE_SECONDS: f32 = 1.0 / 2.6;
const ACCENT_SECONDS: f32 = 1.0 / 20.0;
/// How slowly the pulses, the breath, and the hiss reach a new loudness.
const FADE_SECONDS: [f32; 3] = [0.007, 0.004, 0.003];
/// Resonance of the nose in hertz, its width, and how far an open nose moves what it takes away.
const NOSE: f32 = 270.0;
const NOSE_WIDTH: f32 = 100.0;
const OPEN_NOSE: f32 = 190.0;

/// How much a sound shuts the mouth, from least to most. Sounds further on bend those before them.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Rank {
    Silence,
    Breath,
    Vowel,
    Glide,
    Nasal,
    Hiss,
    Puff,
    Closure,
    Burst,
}

/// How a speech sound is made, for a deep voice.
#[derive(Clone, Copy)]
pub(crate) struct Phone {
    /// The three resonances that tell sounds apart, in hertz, and their widths.
    formants: [f32; 3],
    widths: [f32; 3],
    /// Loudness of the pulses, of breath through the throat, and of hiss at the teeth or lips.
    voice: f32,
    breath: f32,
    hiss: f32,
    /// Where the hiss is loudest, and how wide it is, in hertz.
    hiss_at: [f32; 2],
    /// How far the nose is open.
    nose: f32,
    seconds: f32,
    rank: Rank,
    /// Seconds that a change takes inside this sound and inside its neighbor.
    bend: [f32; 2],
}

const VOWEL: Phone = Phone {
    formants: [500.0, 1_450.0, 2_450.0],
    widths: [65.0, 95.0, 150.0],
    voice: 1.0,
    breath: 0.0,
    hiss: 0.0,
    hiss_at: [3_000.0, 3_000.0],
    nose: 0.0,
    seconds: 0.1,
    rank: Rank::Vowel,
    bend: [0.045, 0.045],
};

/// An open mouth, told apart by its first two resonances.
const fn vowel(first: f32, second: f32, third: f32, seconds: f32) -> Phone {
    Phone {
        formants: [first, second, third],
        seconds,
        ..VOWEL
    }
}

/// A mouth on its way from one vowel to another, such as in "way".
const fn glide(first: f32, second: f32, third: f32) -> Phone {
    Phone {
        formants: [first, second, third],
        widths: [60.0, 110.0, 190.0],
        voice: 0.62,
        seconds: 0.06,
        rank: Rank::Glide,
        bend: [0.03, 0.065],
        ..VOWEL
    }
}

/// A closed mouth and an open nose.
const fn nasal(second: f32, third: f32) -> Phone {
    Phone {
        formants: [330.0, second, third],
        widths: [90.0, 220.0, 260.0],
        voice: 0.55,
        nose: 1.0,
        seconds: 0.065,
        rank: Rank::Nasal,
        bend: [0.012, 0.04],
        ..VOWEL
    }
}

/// Air through a narrow gap, with the voice under it or without.
const fn hissing(second: f32, third: f32, hiss: f32, at: [f32; 2], voice: f32) -> Phone {
    Phone {
        formants: [330.0, second, third],
        widths: [180.0, 110.0, 200.0],
        voice,
        hiss,
        hiss_at: at,
        seconds: 0.09,
        rank: Rank::Hiss,
        bend: [0.025, 0.04],
        ..VOWEL
    }
}

/// The moment before a burst, when no air gets out.
const fn closed(second: f32, third: f32, voice: f32) -> Phone {
    Phone {
        formants: [210.0, second, third],
        widths: [70.0, 130.0, 220.0],
        voice,
        seconds: 0.06,
        rank: Rank::Closure,
        bend: [0.02, 0.045],
        ..VOWEL
    }
}

/// The pop when the mouth opens again.
const fn burst(second: f32, third: f32, hiss: f32, at: [f32; 2]) -> Phone {
    Phone {
        formants: [300.0, second, third],
        widths: [180.0, 130.0, 220.0],
        voice: 0.0,
        breath: 0.25,
        hiss,
        hiss_at: at,
        seconds: 0.012,
        rank: Rank::Burst,
        bend: [0.005, 0.045],
        ..VOWEL
    }
}

/// The breath after a pop without voice.
const fn puff(second: f32, third: f32) -> Phone {
    Phone {
        formants: [400.0, second, third],
        widths: [220.0, 130.0, 220.0],
        voice: 0.0,
        breath: 0.6,
        seconds: 0.035,
        rank: Rank::Puff,
        bend: [0.03, 0.03],
        ..VOWEL
    }
}

/// The sounds of English, under the names of the ARPABET, with values typical of deep voices.
pub(crate) mod phones {
    use super::{Phone, Rank, VOWEL, burst, closed, glide, hissing, nasal, puff, vowel};

    pub(crate) const IY: Phone = vowel(295.0, 2_250.0, 2_950.0, 0.105);
    pub(crate) const IH: Phone = vowel(410.0, 1_920.0, 2_560.0, 0.08);
    pub(crate) const EH: Phone = vowel(560.0, 1_770.0, 2_490.0, 0.1);
    pub(crate) const AE: Phone = vowel(660.0, 1_700.0, 2_420.0, 0.14);
    pub(crate) const AA: Phone = vowel(740.0, 1_180.0, 2_500.0, 0.145);
    pub(crate) const AO: Phone = vowel(590.0, 900.0, 2_520.0, 0.14);
    pub(crate) const UH: Phone = vowel(460.0, 1_120.0, 2_300.0, 0.08);
    pub(crate) const UW: Phone = vowel(320.0, 980.0, 2_240.0, 0.105);
    pub(crate) const AH: Phone = vowel(630.0, 1_220.0, 2_480.0, 0.095);
    pub(crate) const ER: Phone = vowel(470.0, 1_310.0, 1_650.0, 0.12);
    pub(crate) const AX: Phone = vowel(500.0, 1_450.0, 2_450.0, 0.05);
    pub(crate) const EY: [Phone; 2] = [
        vowel(480.0, 1_900.0, 2_560.0, 0.07),
        vowel(340.0, 2_180.0, 2_720.0, 0.06),
    ];
    pub(crate) const AY: [Phone; 2] = [
        vowel(700.0, 1_200.0, 2_500.0, 0.09),
        vowel(400.0, 1_980.0, 2_560.0, 0.065),
    ];
    pub(crate) const OW: [Phone; 2] = [
        vowel(540.0, 1_060.0, 2_350.0, 0.08),
        vowel(400.0, 860.0, 2_300.0, 0.06),
    ];
    pub(crate) const AW: [Phone; 2] = [
        vowel(700.0, 1_260.0, 2_500.0, 0.09),
        vowel(430.0, 940.0, 2_350.0, 0.07),
    ];

    pub(crate) const W: Phone = glide(290.0, 700.0, 2_150.0);
    pub(crate) const Y: Phone = glide(260.0, 2_200.0, 2_950.0);
    pub(crate) const R: Phone = glide(330.0, 1_100.0, 1_500.0);
    pub(crate) const L: Phone = glide(340.0, 1_080.0, 2_700.0);
    pub(crate) const M: Phone = nasal(1_000.0, 2_200.0);
    pub(crate) const N: Phone = nasal(1_650.0, 2_600.0);
    pub(crate) const NG: Phone = nasal(2_000.0, 2_600.0);

    pub(crate) const S: Phone = hissing(1_720.0, 2_620.0, 0.55, [5_600.0, 2_600.0], 0.0);
    pub(crate) const Z: Phone = hissing(1_720.0, 2_620.0, 0.3, [5_600.0, 2_600.0], 0.28);
    pub(crate) const SH: Phone = hissing(1_900.0, 2_560.0, 0.65, [3_100.0, 1_500.0], 0.0);
    pub(crate) const F: Phone = hissing(1_100.0, 2_200.0, 0.1, [5_000.0, 9_000.0], 0.0);
    pub(crate) const V: Phone = hissing(1_100.0, 2_200.0, 0.05, [5_000.0, 9_000.0], 0.42);
    pub(crate) const TH: Phone = hissing(1_500.0, 2_600.0, 0.08, [6_000.0, 8_000.0], 0.0);
    pub(crate) const DH: Phone = Phone {
        seconds: 0.045,
        ..hissing(1_450.0, 2_600.0, 0.03, [6_000.0, 8_000.0], 0.5)
    };
    pub(crate) const H: Phone = Phone {
        voice: 0.12,
        breath: 0.55,
        seconds: 0.055,
        rank: Rank::Breath,
        widths: [180.0, 120.0, 180.0],
        ..VOWEL
    };

    pub(crate) const P: [Phone; 3] = [
        closed(900.0, 2_300.0, 0.0),
        burst(900.0, 2_300.0, 0.16, [900.0, 1_200.0]),
        puff(1_000.0, 2_300.0),
    ];
    pub(crate) const B: [Phone; 2] = [
        closed(900.0, 2_300.0, 0.3),
        burst(900.0, 2_300.0, 0.12, [700.0, 1_000.0]),
    ];
    pub(crate) const T: [Phone; 3] = [
        closed(1_750.0, 2_680.0, 0.0),
        burst(1_750.0, 2_680.0, 0.4, [4_300.0, 2_600.0]),
        puff(1_750.0, 2_680.0),
    ];
    pub(crate) const D: [Phone; 2] = [
        closed(1_750.0, 2_680.0, 0.3),
        burst(1_750.0, 2_680.0, 0.26, [3_900.0, 2_600.0]),
    ];
    pub(crate) const K: [Phone; 3] = [
        closed(1_750.0, 2_300.0, 0.0),
        burst(1_750.0, 2_300.0, 0.4, [1_900.0, 700.0]),
        puff(1_750.0, 2_400.0),
    ];
    pub(crate) const G: [Phone; 2] = [
        closed(1_750.0, 2_300.0, 0.3),
        burst(1_750.0, 2_300.0, 0.28, [1_800.0, 700.0]),
    ];
    pub(crate) const CH: [Phone; 3] = [
        closed(1_800.0, 2_600.0, 0.0),
        burst(1_800.0, 2_600.0, 0.42, [3_300.0, 1_600.0]),
        Phone {
            seconds: 0.06,
            ..SH
        },
    ];
    pub(crate) const SILENCE: Phone = Phone {
        voice: 0.0,
        seconds: 0.2,
        rank: Rank::Silence,
        bend: [0.05, 0.03],
        ..VOWEL
    };
}

/// One speech sound of a phrase.
#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub(crate) phone: Phone,
    pub(crate) seconds: f32,
    pub(crate) level: f32,
    /// Whether the pitch of an accent holds here.
    pub(crate) accent: f32,
}

impl Segment {
    pub(crate) fn new(phone: Phone) -> Self {
        Self {
            phone,
            seconds: phone.seconds,
            level: 1.0,
            accent: 0.0,
        }
    }
}

/// Who speaks.
#[derive(Clone, Copy)]
pub(crate) struct Person {
    /// Lowest pitch of the voice in hertz.
    pub(crate) pitch: f32,
    /// How much shorter the throat is than that of a tall man.
    pub(crate) throat: f32,
    /// How far the melody of the voice goes up and down, relative to the usual.
    pub(crate) lively: f32,
    /// Speed relative to careful talk.
    pub(crate) pace: f32,
    /// Share of a cycle during which the voice box is open.
    pub(crate) open: f32,
    /// Where the pulses start to lose their brightness, in hertz.
    pub(crate) soft: f32,
    pub(crate) breath: f32,
}

/// A resonance with unity gain at zero, as a section of a tube.
#[derive(Clone, Copy, Default)]
struct Tube {
    a: f32,
    b: f32,
    c: f32,
    z: [f32; 2],
}

impl Tube {
    fn tune(&mut self, frequency: f32, width: f32) {
        let radius = (-PI * width / SLOW_RATE).exp();
        self.c = -radius * radius;
        self.b = 2.0 * radius * (TAU * frequency / SLOW_RATE).cos();
        self.a = 1.0 - self.b - self.c;
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.a * input + self.b * self.z[0] + self.c * self.z[1];
        self.z = [out, self.z[0]];
        out
    }
}

/// The opposite of a [`Tube`]: takes one resonance away.
#[derive(Clone, Copy, Default)]
struct Trap {
    a: f32,
    b: f32,
    c: f32,
    z: [f32; 2],
}

impl Trap {
    fn tune(&mut self, frequency: f32, width: f32) {
        let mut tube = Tube::default();
        tube.tune(frequency, width);
        self.a = 1.0 / tube.a;
        self.b = -tube.b / tube.a;
        self.c = -tube.c / tube.a;
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.a * input + self.b * self.z[0] + self.c * self.z[1];
        self.z = [input, self.z[0]];
        out
    }
}

/// A band around one pitch, with unity gain at its center.
#[derive(Clone, Copy, Default)]
struct Band {
    b: f32,
    a: [f32; 2],
    z: [f32; 2],
}

impl Band {
    fn tune(&mut self, frequency: f32, width: f32) {
        let (sin, cos) = (TAU * (frequency / SLOW_RATE).min(0.45)).sin_cos();
        let alpha = sin * 0.5 * width / frequency;
        let scale = 1.0 / (1.0 + alpha);
        self.b = alpha * scale;
        self.a = [-2.0 * cos * scale, (1.0 - alpha) * scale];
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.b * input + self.z[0];
        self.z[0] = self.z[1] - self.a[0] * out;
        self.z[1] = -self.b * input - self.a[1] * out;
        out
    }
}

/// Room for the longest phrase; what does not fit goes unsaid.
const MOST_SEGMENTS: usize = 96;

/// What is about to be said, without any memory taken while it plays.
pub(crate) struct Phrase {
    segments: [Segment; MOST_SEGMENTS],
    count: usize,
}

impl Phrase {
    pub(crate) fn new() -> Self {
        Self {
            segments: [Segment::new(phones::SILENCE); MOST_SEGMENTS],
            count: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.count = 0;
    }

    pub(crate) fn push(&mut self, segment: Segment) {
        if self.count < MOST_SEGMENTS {
            self.segments[self.count] = segment;
            self.count += 1;
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    pub(crate) fn segments_mut(&mut self) -> &mut [Segment] {
        &mut self.segments[..self.count]
    }

    fn at(&self, index: isize) -> Segment {
        usize::try_from(index)
            .ok()
            .filter(|index| *index < self.count)
            .map_or(Segment::new(phones::SILENCE), |index| self.segments[index])
    }
}

/// The voice box and the throat of one speaker.
pub(crate) struct Mouth {
    random: Random,
    person: Person,
    index: usize,
    elapsed: f32,
    /// Phrase and accent parts of the pitch, each behind two equal smoothers.
    phrase: [f32; 2],
    accent: [f32; 2],
    /// How far the current pulse is, and the loudness and speed that set it apart from the others.
    turns: f32,
    period: [f32; 2],
    tilt: f32,
    /// Loudness of the pulses, the breath, and the hiss, and where each is going.
    levels: [f32; 3],
    targets: [f32; 3],
    tubes: [Tube; 5],
    nose: (Tube, Trap),
    hiss: [Band; 2],
    /// Slow unsteadiness of the pitch.
    drift: f32,
}

impl Mouth {
    pub(crate) fn new(random: Random, person: Person) -> Self {
        let mut mouth = Self {
            random,
            person,
            index: usize::MAX,
            elapsed: 0.0,
            phrase: [0.0; 2],
            accent: [0.0; 2],
            turns: 0.0,
            period: [0.0, 1.0],
            tilt: 0.0,
            levels: [0.0; 3],
            targets: [0.0; 3],
            tubes: [Tube::default(); 5],
            nose: (Tube::default(), Trap::default()),
            hiss: [Band::default(); 2],
            drift: 0.0,
        };
        mouth.become_person(person);
        mouth
    }

    /// Somebody else speaks from now on.
    pub(crate) fn become_person(&mut self, person: Person) {
        self.person = person;
        // The two highest resonances belong to the speaker, not to what is said.
        self.tubes[3].tune(3_350.0 * person.throat, 240.0);
        self.tubes[4].tune(4_000.0 * person.throat, 320.0);
    }

    /// Starts to say a phrase, with a push of `lift` that raises the pitch and then fades.
    pub(crate) fn begin(&mut self, lift: f32) {
        self.index = 0;
        self.elapsed = 0.0;
        self.phrase[0] += lift;
    }

    pub(crate) fn is_silent(&self, phrase: &Phrase) -> bool {
        self.index >= phrase.len()
    }

    /// The value of something that `phrase` moves smoothly from sound to sound.
    fn bent(&self, phrase: &Phrase, value: impl Fn(&Phone) -> f32) -> f32 {
        let index = self.index as isize;
        let here = phrase.at(index);
        let [before, after] = [phrase.at(index - 1), phrase.at(index + 1)];
        let own = value(&here.phone);
        let edge = |other: &Segment| -> (f32, f32) {
            let theirs = value(&other.phone);
            // Silence has no place of its own.
            if other.phone.rank == Rank::Silence {
                return (own, 0.02);
            }
            if here.phone.rank == Rank::Silence {
                return (theirs, 0.02);
            }
            let seconds = if here.phone.rank >= other.phone.rank {
                here.phone.bend[0]
            } else {
                other.phone.bend[1]
            };
            ((own + theirs) * 0.5, seconds)
        };
        let (first, mut rise) = edge(&before);
        let (last, mut fall) = edge(&after);
        let room = here.seconds;
        if rise + fall > room {
            let fit = room / (rise + fall);
            rise *= fit;
            fall *= fit;
        }
        // A sound that is cut short does not quite reach its place.
        let ease = |along: f32| {
            let along = along.clamp(0.0, 1.0);
            along * along * (3.0 - 2.0 * along)
        };
        let reach = (room / (here.phone.bend[0] + 0.03)).min(1.0);
        let place = (first + last) * 0.5
            + (own - (first + last) * 0.5)
                * if here.phone.rank <= Rank::Vowel {
                    0.55 + 0.45 * reach
                } else {
                    1.0
                };
        if self.elapsed < rise {
            first + (place - first) * ease(self.elapsed / rise)
        } else if self.elapsed > room - fall {
            last + (place - last) * ease((room - self.elapsed) / fall)
        } else {
            place
        }
    }

    /// Renders the next frames of `phrase` at the slow rate and moves on.
    pub(crate) fn render(&mut self, phrase: &Phrase, output: &mut [f32; SLOW_FRAMES]) {
        let mut accent = 0.0;
        if self.index < phrase.len() {
            let here = phrase.at(self.index as isize);
            let throat = self.person.throat;
            for formant in 0..3 {
                let frequency = self.bent(phrase, |phone| phone.formants[formant]) * throat;
                let width = self.bent(phrase, |phone| phone.widths[formant]);
                self.tubes[formant].tune(frequency.max(180.0), width * throat);
            }
            let nose = self.bent(phrase, |phone| phone.nose);
            // The two cancel out while the nose is shut.
            self.nose.0.tune(NOSE, NOSE_WIDTH);
            self.nose.1.tune(NOSE + OPEN_NOSE * nose, NOSE_WIDTH);
            if here.phone.hiss > 0.0 {
                let [at, width] = here.phone.hiss_at;
                self.hiss[0].tune(at * throat.sqrt(), width);
                self.hiss[1].tune(at * throat.sqrt() * 1.15, width * 1.4);
            }
            self.targets = [
                here.phone.voice * here.level,
                here.phone.breath * here.level,
                here.phone.hiss * here.level,
            ];
            accent = here.accent;
            self.elapsed += BLOCK_SECONDS;
            if self.elapsed >= here.seconds {
                self.elapsed -= here.seconds;
                self.index += 1;
            }
        } else {
            self.targets = [0.0; 3];
        }
        // An impulse for the phrase and a step for each accent.
        let slow = smoothing(BLOCK_SECONDS, PHRASE_SECONDS);
        self.phrase[1] += slow * (self.phrase[0] - self.phrase[1]);
        self.phrase[0] -= slow * self.phrase[0];
        let quick = smoothing(BLOCK_SECONDS, ACCENT_SECONDS);
        self.accent[0] += quick * (accent - self.accent[0]);
        self.accent[1] += quick * (self.accent[0] - self.accent[1]);
        self.drift += 0.01 * (self.random.noise() - self.drift);
        let pitch = self.person.pitch
            * (self.person.lively * (self.phrase[1] + self.accent[1]) + 0.35 * self.drift).exp();
        let base = pitch / SLOW_RATE;
        let share = FADE_SECONDS.map(|seconds| smoothing(1.0 / SLOW_RATE, seconds));
        let tilt = 1.0 - (-TAU * self.person.soft / SLOW_RATE).exp();
        for sample in output {
            for ((level, target), share) in self.levels.iter_mut().zip(self.targets).zip(share) {
                *level += share * (target - *level);
            }
            self.turns += base * self.period[1];
            if self.turns >= 1.0 {
                self.turns -= 1.0;
                // No two pulses are quite the same length or loudness.
                self.period = [
                    1.0 + 0.05 * self.random.noise(),
                    1.0 + 0.012 * self.random.noise(),
                ];
            }
            let noise = self.random.noise();
            let along = self.turns / self.person.open;
            let (pulse, open) = if along < 1.0 {
                (along * (2.0 - 3.0 * along) * self.period[0], 1.0)
            } else {
                (0.0, 0.45)
            };
            self.tilt += tilt * (pulse - self.tilt);
            let source = self.tilt * self.levels[0]
                + noise * open * (self.person.breath * self.levels[0] + 0.11 * self.levels[1]);
            let mut sound = self.nose.1.process(self.nose.0.process(source));
            for tube in &mut self.tubes {
                sound = tube.process(sound);
            }
            // The lips radiate the higher part better; the pulses above already count for it.
            let [first, second] = &mut self.hiss;
            let hiss = second.process(first.process(noise)) * self.levels[2];
            *sample = sound + hiss;
        }
    }
}
