//! Procedural soundscape layers, rendered block by block without any recording.
//!
//! Each [`LayerKind`] has a voice that adds its sound to a stereo block. A layer is one thing, so that
//! a mix is made of parts the listener can tell apart. Rain itself is a field of drops, whose cost does
//! not depend on how many fall, and each surface is only the drops that land on it, written ahead one
//! at a time. A fire, animals, people, and machines are likewise only themselves, without the place
//! around them, and some of them rest between one sound and the next. [`Variation`] moves the level of any layer the
//! way weather does.

mod birds;
mod cafe;
mod desk;
mod drops;
mod dsp;
mod field;
mod fire;
mod insects;
mod lanes;
mod machines;
mod nature;
mod noise;
mod pane;
mod rain;
mod rests;
mod room;
mod shower;
mod space;
mod surfaces;
mod thunder;
mod variation;
mod voices;

#[cfg(test)]
mod tests;

use birds::{Birds, Owl};
use cafe::{Crockery, Espresso};
use desk::{Pages, Pencil};
use dsp::{Random, from_decibels, soften_peak};
use fire::Fire;
use insects::Crickets;
use machines::{Train, Ventilation};
use nature::{Stream, Waves, Wind};
use noise::{Noise, NoiseColor};
use rain::{DistantRain, OpenRain};
use serde::{Deserialize, Serialize};
use surfaces::{GlassDrops, LeafDrops, PavementDrips};
use thunder::Thunder;
use voices::Murmur;

pub use dsp::{BLOCK_FRAMES, Block, Frame, SAMPLE_RATE};
pub use variation::{HIGHEST_DECIBELS, LOWEST_DECIBELS, Variation, gain};

/// Seconds that a sound which comes now and then rests on average, unless told otherwise.
pub const DEFAULT_PAUSE_SECONDS: f32 = 30.0;
/// The shortest and longest average rest, in seconds.
pub const PAUSE_SECONDS: std::ops::RangeInclusive<f32> = 15.0..=1_800.0;

/// A sound that adds itself to a block.
trait Voice: Send {
    /// `strength` is the amplitude relative to the usual one. Weather gets denser and brighter
    /// with it, not only louder.
    fn render(&mut self, block: &mut Block, strength: f32);

    /// Sets how long the voice rests on average between two of its sounds, in seconds.
    ///
    /// It holds from the next block, also for the rest that is under way. Sounds without rests
    /// ignore it.
    fn set_pause(&mut self, _seconds: f32) {}
}

/// Every sound the app can generate.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerKind {
    White,
    Pink,
    Brown,
    RainDistant,
    RainSteady,
    RainHeavy,
    RainLeaves,
    RainWindow,
    RainDripping,
    Thunder,
    Wind,
    Stream,
    Waves,
    Fire,
    Crickets,
    Birds,
    Owl,
    Voices,
    Cups,
    Espresso,
    Pages,
    Pencil,
    Ventilation,
    Train,
}

impl LayerKind {
    pub const ALL: [Self; 24] = [
        Self::White,
        Self::Pink,
        Self::Brown,
        Self::RainDistant,
        Self::RainSteady,
        Self::RainHeavy,
        Self::RainLeaves,
        Self::RainWindow,
        Self::RainDripping,
        Self::Thunder,
        Self::Wind,
        Self::Stream,
        Self::Waves,
        Self::Fire,
        Self::Crickets,
        Self::Birds,
        Self::Owl,
        Self::Voices,
        Self::Cups,
        Self::Espresso,
        Self::Pages,
        Self::Pencil,
        Self::Ventilation,
        Self::Train,
    ];

    /// The name this kind is stored under.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Pink => "pink",
            Self::Brown => "brown",
            Self::RainDistant => "rain-distant",
            Self::RainSteady => "rain-steady",
            Self::RainHeavy => "rain-heavy",
            Self::RainLeaves => "rain-leaves",
            Self::RainWindow => "rain-window",
            Self::RainDripping => "rain-dripping",
            Self::Thunder => "thunder",
            Self::Wind => "wind",
            Self::Stream => "stream",
            Self::Waves => "waves",
            Self::Fire => "fire",
            Self::Crickets => "crickets",
            Self::Birds => "birds",
            Self::Owl => "owl",
            Self::Voices => "voices",
            Self::Cups => "cups",
            Self::Espresso => "espresso",
            Self::Pages => "pages",
            Self::Pencil => "pencil",
            Self::Ventilation => "ventilation",
            Self::Train => "train",
        }
    }

    /// The kind stored under `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// Correction that brings every voice to a loudness that suits a mix, in decibels.
    const fn trim(self) -> f32 {
        match self {
            Self::White
            | Self::Pink
            | Self::Brown
            | Self::RainSteady
            | Self::Thunder
            | Self::Wind
            | Self::Waves => 0.0,
            Self::Fire | Self::Cups => 3.0,
            Self::Train => 4.0,
            Self::Ventilation | Self::Owl => 5.0,
            Self::Voices => 6.0,
            Self::Crickets | Self::Pages => 8.0,
            Self::Birds | Self::Espresso => 9.0,
            Self::Pencil => 10.0,
            Self::RainWindow => 5.0,
            Self::RainDripping => 6.0,
            Self::Stream => 4.0,
            Self::RainLeaves => 8.0,
            Self::RainDistant => -2.5,
            Self::RainHeavy => -4.5,
        }
    }

    fn voice(self, random: Random) -> Box<dyn Voice> {
        match self {
            Self::White => Box::new(Noise::new(NoiseColor::White, random)),
            Self::Pink => Box::new(Noise::new(NoiseColor::Pink, random)),
            Self::Brown => Box::new(Noise::new(NoiseColor::Brown, random)),
            Self::RainDistant => Box::new(DistantRain::new(random)),
            Self::RainSteady => Box::new(OpenRain::steady(random)),
            Self::RainHeavy => Box::new(OpenRain::heavy(random)),
            Self::RainLeaves => Box::new(LeafDrops::new(random)),
            Self::RainWindow => Box::new(GlassDrops::new(random)),
            Self::RainDripping => Box::new(PavementDrips::new(random)),
            Self::Thunder => Box::new(Thunder::new(random)),
            Self::Wind => Box::new(Wind::new(random)),
            Self::Stream => Box::new(Stream::new(random)),
            Self::Waves => Box::new(Waves::new(random)),
            Self::Fire => Box::new(Fire::new(random)),
            Self::Crickets => Box::new(Crickets::new(random)),
            Self::Birds => Box::new(Birds::new(random)),
            Self::Owl => Box::new(Owl::new(random)),
            Self::Voices => Box::new(Murmur::new(random)),
            Self::Cups => Box::new(Crockery::new(random)),
            Self::Espresso => Box::new(Espresso::new(random)),
            Self::Pages => Box::new(Pages::new(random)),
            Self::Pencil => Box::new(Pencil::new(random)),
            Self::Ventilation => Box::new(Ventilation::new(random)),
            Self::Train => Box::new(Train::new(random)),
        }
    }
}

/// One generated layer that plays forever.
pub struct Generator {
    voice: Box<dyn Voice>,
    trim: f32,
}

impl Generator {
    /// The same seed always gives the same sound.
    pub fn new(kind: LayerKind, seed: u64) -> Self {
        Self {
            voice: kind.voice(Random::new(seed)),
            trim: from_decibels(kind.trim()),
        }
    }

    /// Sets how long a sound that comes now and then rests on average, within [`PAUSE_SECONDS`].
    /// Sounds that never rest ignore it.
    pub fn set_pause(&mut self, seconds: f32) {
        self.voice
            .set_pause(seconds.clamp(*PAUSE_SECONDS.start(), *PAUSE_SECONDS.end()));
    }

    /// Fills `block` with the next frames at `strength` times the usual amplitude. No sample
    /// leaves the range from -1 to 1.
    pub fn render(&mut self, block: &mut Block, strength: f32) {
        block.fill([0.0; 2]);
        self.voice.render(block, strength);
        for frame in block {
            for sample in frame {
                *sample = soften_peak(*sample * self.trim);
            }
        }
    }
}
