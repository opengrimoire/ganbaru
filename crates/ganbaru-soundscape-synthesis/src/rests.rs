//! The silence between the sounds of a voice that comes now and then.

use crate::DEFAULT_PAUSE_SECONDS;
use crate::dsp::{BLOCK_FRAMES, RATE, Random};

const BLOCK_SECONDS: f32 = BLOCK_FRAMES as f32 / RATE;
/// Length of a rest as a share of the usual one.
const SPREAD: [f32; 2] = [0.45, 1.55];
/// Shares of a usual rest within which the first sound comes, so that a layer is heard soon after it
/// is added.
const FIRST: [f32; 2] = [0.1, 0.35];

pub(crate) struct Rest {
    usual_seconds: f32,
    /// Share of a usual rest that is left, so that a new usual length holds at once.
    left: f32,
}

impl Rest {
    pub(crate) fn new(random: &mut Random) -> Self {
        Self {
            usual_seconds: DEFAULT_PAUSE_SECONDS,
            left: random.between(FIRST[0], FIRST[1]),
        }
    }

    pub(crate) fn set_usual(&mut self, seconds: f32) {
        self.usual_seconds = seconds;
    }

    /// Rests for one block. Returns whether the next sound is due, and then starts over. Rests get
    /// shorter while the layer is stronger.
    pub(crate) fn is_over(&mut self, random: &mut Random, strength: f32) -> bool {
        self.left -= BLOCK_SECONDS * strength / self.usual_seconds;
        let over = self.left <= 0.0;
        if over {
            self.left = random.between(SPREAD[0], SPREAD[1]);
        }
        over
    }
}
