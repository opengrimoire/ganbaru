//! Reflections that place a sound inside a room or under trees.

use crate::dsp::{Block, OnePole, RATE};

/// Delay line lengths in frames, without common factors so their echoes never line up.
const LINE_FRAMES: [usize; 4] = [1_103, 1_447, 1_811, 2_239];

/// A small feedback network of four damped delay lines.
pub(crate) struct Room {
    lines: [Box<[f32]>; 4],
    positions: [usize; 4],
    damping: [OnePole; 4],
    feedback: [f32; 4],
    wet: f32,
    dry: f32,
}

impl Room {
    /// `seconds` is how long the room rings (to -60 dB), `cutoff` how dull its walls are, and
    /// `wet` how much of the result is reflections, from 0 to 1.
    pub(crate) fn new(seconds: f32, cutoff: f32, wet: f32) -> Self {
        Self {
            lines: LINE_FRAMES.map(|frames| vec![0.0; frames].into_boxed_slice()),
            positions: [0; 4],
            damping: std::array::from_fn(|_| OnePole::low_pass(cutoff)),
            feedback: LINE_FRAMES
                .map(|frames| 10.0_f32.powf(-3.0 * frames as f32 / RATE / seconds)),
            wet,
            dry: 1.0 - wet * 0.5,
        }
    }

    pub(crate) fn process(&mut self, block: &mut Block) {
        for frame in block {
            let mut out = [0.0; 4];
            for (line, value) in out.iter_mut().enumerate() {
                *value = self.damping[line].low(self.lines[line][self.positions[line]])
                    * self.feedback[line];
            }
            // Each line feeds every other through an orthogonal (Hadamard) mix, which keeps energy.
            let [a, b, c, d] = out;
            let mixed = [
                0.5 * (a + b + c + d),
                0.5 * (a - b + c - d),
                0.5 * (a + b - c - d),
                0.5 * (a - b - c + d),
            ];
            for line in 0..4 {
                let input = frame[line & 1];
                // The tiny offset keeps a silent room out of the slow denormal range.
                self.lines[line][self.positions[line]] = mixed[line] + input + 1e-18;
                self.positions[line] += 1;
                if self.positions[line] == LINE_FRAMES[line] {
                    self.positions[line] = 0;
                }
            }
            frame[0] = frame[0] * self.dry + (a - c) * self.wet;
            frame[1] = frame[1] * self.dry + (b - d) * self.wet;
        }
    }
}
