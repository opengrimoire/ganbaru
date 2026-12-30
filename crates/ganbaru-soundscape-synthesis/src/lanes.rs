//! Eight values computed in step, written so the compiler turns them into vector instructions.

use std::ops::{Add, Mul, Sub};

use crate::dsp::Random;

pub(crate) const LANES: usize = 8;

/// One value for each lane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(align(16))]
pub(crate) struct Lanes(pub(crate) [f32; LANES]);

impl Lanes {
    #[inline(always)]
    fn zip(self, other: Self, combine: impl Fn(f32, f32) -> f32) -> Self {
        Self(std::array::from_fn(|lane| {
            combine(self.0[lane], other.0[lane])
        }))
    }

    pub(crate) fn all(value: f32) -> Self {
        Self([value; LANES])
    }

    /// The sum of every lane.
    #[inline(always)]
    pub(crate) fn sum(self) -> f32 {
        let [a, b, c, d, e, f, g, h] = self.0;
        ((a + e) + (b + f)) + ((c + g) + (d + h))
    }
}

impl Add for Lanes {
    type Output = Self;

    #[inline(always)]
    fn add(self, other: Self) -> Self {
        self.zip(other, |a, b| a + b)
    }
}

impl Sub for Lanes {
    type Output = Self;

    #[inline(always)]
    fn sub(self, other: Self) -> Self {
        self.zip(other, |a, b| a - b)
    }
}

impl Mul for Lanes {
    type Output = Self;

    #[inline(always)]
    fn mul(self, other: Self) -> Self {
        self.zip(other, |a, b| a * b)
    }
}

/// White noise with its own sequence in every lane.
#[derive(Clone, Copy)]
#[repr(align(16))]
pub(crate) struct NoiseLanes([u32; LANES]);

impl NoiseLanes {
    pub(crate) fn new(random: &mut Random) -> Self {
        // The generator stays at zero once it is there, so no lane may start with it.
        Self(std::array::from_fn(|_| random.bits() | 1))
    }

    /// The next value of every lane, from -1 to 1 (Marsaglia, "Xorshift RNGs").
    #[inline(always)]
    pub(crate) fn next(&mut self) -> Lanes {
        let mut bits = self.0;
        for value in &mut bits {
            *value ^= *value << 13;
        }
        for value in &mut bits {
            *value ^= *value >> 17;
        }
        for value in &mut bits {
            *value ^= *value << 5;
        }
        self.0 = bits;
        Lanes(bits.map(|bits| bits as i32 as f32)) * Lanes::all(1.0 / 2_147_483_648.0)
    }
}
