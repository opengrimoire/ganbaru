//! Colors with 8 bits for each channel, and the math on them.

use std::fmt;

/// A step of the lightness walk, and how many of them a walk takes at most.
const WALK_STEP: f64 = 0.02;
const WALK_STEPS: usize = 60;

/// An sRGB color as `0xRRGGBBAA`.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Color(pub u32);

/// A color in OKLab, where equal steps of lightness look equal.
#[derive(Clone, Copy)]
struct Oklab {
    lightness: f64,
    a: f64,
    b: f64,
}

impl Color {
    pub const BLACK: Self = Self(0x0000_00FF);
    pub const WHITE: Self = Self(0xFFFF_FFFF);

    /// Red, green, blue, and opacity.
    pub const fn channels(self) -> [u8; 4] {
        self.0.to_be_bytes()
    }

    /// The same color with another opacity, from 0 to 1.
    pub fn with_opacity(self, opacity: f64) -> Self {
        let [r, g, b, _] = self.channels();
        Self(u32::from_be_bytes([r, g, b, channel(opacity * 255.0)]))
    }

    /// Mixes the color with `other` in sRGB, with the opacity of `self`. `weight` is the part of
    /// `self` in the result, from 0 to 1.
    pub fn mix(self, other: Self, weight: f64) -> Self {
        let [r, g, b, a] = self.channels();
        let [other_r, other_g, other_b, _] = other.channels();
        let rest = 1.0 - weight;
        let blend = |own: u8, other: u8| channel(f64::from(own) * weight + f64::from(other) * rest);
        Self(u32::from_be_bytes([
            blend(r, other_r),
            blend(g, other_g),
            blend(b, other_b),
            a,
        ]))
    }

    /// The relative luminance of WCAG 2.1, from 0 to 1.
    pub fn luminance(self) -> f64 {
        let [r, g, b, _] = self.channels();
        0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
    }

    /// The contrast ratio of WCAG 2.1, from 1 to 21.
    pub fn contrast(self, other: Self) -> f64 {
        let (own, other) = (self.luminance(), other.luminance());
        (own.max(other) + 0.05) / (own.min(other) + 0.05)
    }

    /// A text color with at least the contrast `target` on this background. The order is `ink`,
    /// `canvas`, black or white, and then the nearest lightness of the better one.
    pub fn readable_foreground(self, ink: Self, canvas: Self, target: f64) -> Self {
        let ink_contrast = self.contrast(ink);
        if ink_contrast >= target {
            return ink;
        }
        let canvas_contrast = self.contrast(canvas);
        if canvas_contrast >= target {
            return canvas;
        }
        let endpoint = self.best_endpoint();
        if self.contrast(endpoint) >= target {
            return endpoint;
        }
        let anchor = if ink_contrast >= canvas_contrast {
            ink
        } else {
            canvas
        };
        self.walk_to_contrast(anchor, target)
    }

    fn best_endpoint(self) -> Self {
        if self.contrast(Self::BLACK) >= self.contrast(Self::WHITE) {
            Self::BLACK
        } else {
            Self::WHITE
        }
    }

    fn walk_to_contrast(self, anchor: Self, target: f64) -> Self {
        let start = Oklab::from(anchor);
        let away = if start.lightness >= Oklab::from(self).lightness {
            WALK_STEP
        } else {
            -WALK_STEP
        };
        self.walk(start, away, target)
            .or_else(|| self.walk(start, -away, target))
            .unwrap_or_else(|| self.best_endpoint())
    }

    fn walk(self, mut candidate: Oklab, step: f64, target: f64) -> Option<Self> {
        for _ in 0..WALK_STEPS {
            let color = Self::from(candidate);
            if color.contrast(self) >= target {
                return Some(color);
            }
            candidate.lightness += step;
            if candidate.lightness <= 0.0 || candidate.lightness >= 1.0 {
                break;
            }
        }
        None
    }
}

impl fmt::Debug for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{:08X}", self.0)
    }
}

impl From<Color> for Oklab {
    fn from(color: Color) -> Self {
        let [r, g, b, _] = color.channels();
        let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        Self {
            lightness: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
        }
    }
}

impl From<Oklab> for Color {
    /// Colors outside sRGB are cut at its edge.
    fn from(Oklab { lightness, a, b }: Oklab) -> Self {
        let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s = (lightness - 0.0894841775 * a - 1.291485548 * b).powi(3);
        Self(u32::from_be_bytes([
            from_linear(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
            from_linear(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
            from_linear(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
            u8::MAX,
        ]))
    }
}

fn to_linear(channel: u8) -> f64 {
    let value = f64::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(value: f64) -> u8 {
    let value = value.clamp(0.0, 1.0);
    channel(if value <= 0.003_130_8 {
        12.92 * value * 255.0
    } else {
        (1.055 * value.powf(1.0 / 2.4) - 0.055) * 255.0
    })
}

fn channel(value: f64) -> u8 {
    // A float cast to an integer stops at the limits of the integer.
    value.round() as u8
}
