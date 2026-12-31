//! The rain itself, near and far. What it hits close to the listener is in `surfaces`.

use crate::Voice;
use crate::drops::{Impact, Place, Tone};
use crate::dsp::{Block, Random};
use crate::field::{DropField, FieldBand, FieldDrops};
use crate::shower::Shower;

const fn band(frequency: f32, level: f32, drops: f32, ring: f32, shared: f32) -> FieldBand {
    FieldBand {
        frequency,
        level,
        drops,
        ring,
        shared,
    }
}

/// Rain on open ground: a hush of far drops with near ones breaking on stone and soil.
pub(crate) struct OpenRain {
    field: DropField,
    shower: Shower,
    near: f32,
}

impl OpenRain {
    pub(crate) fn steady(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(145.0, -42.0, 0.20, 0.024, 0.93),
                    band(310.0, -35.0, 0.30, 0.017, 0.85),
                    band(660.0, -31.0, 0.40, 0.008, 0.55),
                    band(1_400.0, -30.5, 0.42, 0.005, 0.18),
                    band(2_900.0, -32.5, 0.40, 0.003_2, 0.03),
                    band(5_800.0, -37.0, 0.34, 0.002_2, 0.0),
                    band(11_500.0, -43.0, 0.28, 0.001_8, 0.0),
                ],
                FieldDrops {
                    per_second: 900.0,
                    nearest: 6.0,
                    rise: 0.000_5,
                    drift: 3.5,
                    sheets: 3.0,
                },
            ),
            shower: Shower::new(random.fork(), 28.0),
            near: 0.75,
        }
    }

    pub(crate) fn heavy(mut random: Random) -> Self {
        Self {
            field: DropField::new(
                random.fork(),
                &[
                    band(68.0, -30.5, 0.08, 0.040, 0.95),
                    band(145.0, -26.5, 0.12, 0.032, 0.93),
                    band(310.0, -24.5, 0.20, 0.022, 0.87),
                    band(660.0, -25.0, 0.30, 0.012, 0.55),
                    band(1_400.0, -26.0, 0.36, 0.007, 0.18),
                    band(2_900.0, -28.5, 0.36, 0.004, 0.03),
                    band(5_800.0, -32.5, 0.32, 0.001_8, 0.0),
                    band(11_500.0, -38.0, 0.30, 0.001_6, 0.0),
                ],
                FieldDrops {
                    per_second: 3_000.0,
                    nearest: 9.0,
                    rise: 0.000_5,
                    drift: 4.0,
                    sheets: 3.5,
                },
            ),
            shower: Shower::new(random.fork(), 50.0),
            near: 0.45,
        }
    }
}

impl Voice for OpenRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        let strength = self.field.render(block, strength);
        let near = self.near;
        self.shower
            .render(block, strength, |drops, random, offset, loudness| {
                let heard = random.distance_loudness(3.2);
                let place = Place::random(random, 1.0, heard / 6.0);
                let size = random.unit();
                drops.impact(
                    offset,
                    place,
                    Impact {
                        level: near * heard * loudness,
                        attack: 0.000_4,
                        decay: 0.002 + 0.002_5 * size,
                        body: 900.0 - 450.0 * size,
                        top: 5_000.0 - 2_400.0 * size,
                    },
                    &[Tone {
                        frequency: random.between_ratio(260.0, 700.0),
                        decay: 0.004 + 0.006 * size,
                        level: 0.05 * size,
                    }],
                );
            });
    }
}

/// Rain that falls some way off, or outside a closed room: soft, dark, and without single drops.
pub(crate) struct DistantRain {
    field: DropField,
}

impl DistantRain {
    pub(crate) fn new(random: Random) -> Self {
        Self {
            field: DropField::new(
                random,
                &[
                    band(70.0, -34.0, 0.05, 0.060, 0.95),
                    band(150.0, -28.5, 0.10, 0.050, 0.90),
                    band(320.0, -25.5, 0.14, 0.036, 0.78),
                    band(680.0, -26.5, 0.16, 0.024, 0.40),
                    band(1_450.0, -32.0, 0.16, 0.016, 0.10),
                    band(3_000.0, -40.0, 0.14, 0.010, 0.0),
                    band(6_200.0, -50.0, 0.10, 0.008, 0.0),
                ],
                FieldDrops {
                    per_second: 260.0,
                    nearest: 6.0,
                    rise: 0.002,
                    drift: 5.0,
                    sheets: 4.0,
                },
            ),
        }
    }
}

impl Voice for DistantRain {
    fn render(&mut self, block: &mut Block, strength: f32) {
        self.field.render(block, strength);
    }
}
