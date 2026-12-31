//! Drops that fall one by one, at a pace that follows the weather.

use crate::drops::Drops;
use crate::dsp::{Arrivals, Block, Random, Wander, from_decibels};

/// Drops that land close enough to be told apart, at a rate that follows the rain.
pub(crate) struct Shower {
    random: Random,
    arrivals: Arrivals,
    drops: Drops,
    per_second: f32,
}

impl Shower {
    pub(crate) fn new(mut random: Random, per_second: f32) -> Self {
        Self {
            arrivals: Arrivals::new(&mut random, per_second),
            drops: Drops::new(random.fork()),
            random,
            per_second,
        }
    }

    /// Lets `land` place every drop of this block, then adds the block to `output`. `land` gets the
    /// frame the drop starts at and its loudness relative to the usual one.
    pub(crate) fn render(
        &mut self,
        output: &mut Block,
        strength: f32,
        mut land: impl FnMut(&mut Drops, &mut Random, usize, f32),
    ) {
        let per_second = self.per_second * strength;
        let loudness = strength.sqrt();
        while let Some(offset) = self.arrivals.next_in_block(&mut self.random, per_second) {
            land(&mut self.drops, &mut self.random, offset, loudness);
        }
        self.drops.render(output);
    }
}

/// Wind that throws drops at a surface in flurries and then lets go.
pub(crate) struct Gusts {
    wander: Wander,
    decibels: f32,
}

impl Gusts {
    /// `decibels` is how far the flurries swing to either side, and `seconds` how long one lasts on
    /// average.
    pub(crate) fn new(random: Random, decibels: f32, seconds: f32) -> Self {
        Self {
            wander: Wander::new(random, seconds),
            decibels,
        }
    }

    /// Advances by one block and returns the factor of this moment.
    pub(crate) fn advance(&mut self) -> f32 {
        from_decibels(self.decibels * self.wander.advance())
    }
}
