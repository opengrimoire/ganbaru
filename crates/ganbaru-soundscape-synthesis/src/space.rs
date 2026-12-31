//! The open air or the large room around sounds that carry far.
//!
//! Whistles, calls, and voices ring in single narrow bands, which would show the few resonances of a
//! small [`Room`](crate::room::Room). This one is longer and dense enough to hide its own.

use crate::dsp::{Block, Frame, OnePole, RATE, pan_gains};

const LINES: usize = 8;
/// Delay line lengths in frames, all prime so their echoes never line up.
const LINE_FRAMES: [usize; LINES] = [1_237, 1_583, 1_949, 2_311, 2_741, 3_163, 3_593, 4_027];
/// Delays that blur a sound before it enters the lines, per ear.
const BLUR_FRAMES: [[usize; 2]; 2] = [[149, 421], [173, 389]];
const BLUR: f32 = 0.6;

/// Scatters a sound in time without changing its color.
struct Scatter {
    line: Box<[f32]>,
    position: usize,
}

impl Scatter {
    fn new(frames: usize) -> Self {
        Self {
            line: vec![0.0; frames].into_boxed_slice(),
            position: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let late = self.line[self.position];
        let entering = input - BLUR * late;
        self.line[self.position] = entering;
        self.position += 1;
        if self.position == self.line.len() {
            self.position = 0;
        }
        late + BLUR * entering
    }
}

/// A feedback network of eight damped delay lines behind a short blur.
pub(crate) struct Space {
    blur: [[Scatter; 2]; 2],
    lines: [Box<[f32]>; LINES],
    positions: [usize; LINES],
    damping: [OnePole; LINES],
    feedback: [f32; LINES],
}

impl Space {
    /// `seconds` is how long the space rings (to -60 dB) and `cutoff` how dull it is.
    pub(crate) fn new(seconds: f32, cutoff: f32) -> Self {
        Self {
            blur: BLUR_FRAMES.map(|delays| delays.map(Scatter::new)),
            lines: LINE_FRAMES.map(|frames| vec![0.0; frames].into_boxed_slice()),
            positions: [0; LINES],
            damping: std::array::from_fn(|_| OnePole::low_pass(cutoff)),
            feedback: LINE_FRAMES
                .map(|frames| 10.0_f32.powf(-3.0 * frames as f32 / RATE / seconds)),
        }
    }

    /// Adds the reflections of `sound` to `output`.
    pub(crate) fn process(&mut self, sound: &Block, output: &mut Block) {
        for (frame, heard) in sound.iter().zip(output) {
            let entering: [f32; 2] = std::array::from_fn(|ear| {
                let [first, second] = &mut self.blur[ear];
                // The tiny offset keeps a silent space out of the slow denormal range.
                second.process(first.process(frame[ear])) + 1e-18
            });
            let out: [f32; LINES] = std::array::from_fn(|line| {
                self.damping[line].low(self.lines[line][self.positions[line]]) * self.feedback[line]
            });
            // Each line feeds every other through an orthogonal (Householder) mix, which keeps energy.
            let shared = out.iter().sum::<f32>() * (2.0 / LINES as f32);
            for line in 0..LINES {
                self.lines[line][self.positions[line]] = entering[line & 1] + shared - out[line];
                self.positions[line] += 1;
                if self.positions[line] == LINE_FRAMES[line] {
                    self.positions[line] = 0;
                }
            }
            heard[0] += (out[0] - out[2] + out[4] - out[6]) * 0.5;
            heard[1] += (out[1] - out[3] + out[5] - out[7]) * 0.5;
        }
    }
}

const LAG_FRAMES: usize = 32;

/// Where a sound that lasts comes from, as each ear hears it.
pub(crate) struct Spot {
    gains: Frame,
    lags: [usize; 2],
    recent: [f32; LAG_FRAMES],
    cursor: usize,
}

impl Spot {
    /// A spot at `position`, from -1 (left) to 1 (right).
    pub(crate) fn at(position: f32) -> Self {
        let position = position.clamp(-1.0, 1.0);
        // The far ear hears a sound later by up to the width of the head.
        let lag = position * (LAG_FRAMES - 2) as f32;
        Self {
            gains: pan_gains(position * 0.8),
            lags: [lag.max(0.0) as usize, (-lag).max(0.0) as usize],
            recent: [0.0; LAG_FRAMES],
            cursor: 0,
        }
    }

    /// What each ear hears when the spot gives off `sample`.
    #[inline]
    pub(crate) fn hear(&mut self, sample: f32) -> Frame {
        self.recent[self.cursor] = sample;
        let heard = std::array::from_fn(|ear| {
            let late = self.recent[(self.cursor + LAG_FRAMES - self.lags[ear]) % LAG_FRAMES];
            late * self.gains[ear]
        });
        self.cursor = (self.cursor + 1) % LAG_FRAMES;
        heard
    }
}
