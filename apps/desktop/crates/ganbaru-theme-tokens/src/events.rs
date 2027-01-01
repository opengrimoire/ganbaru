//! The colors of events and of the project statuses, which share one palette.

use crate::{Color, FALLBACK_SLOT, Theme};

const TEXT_ON_LIGHT_CALENDAR: Color = Color(0xFFFF_FFFF);
const TEXT_ON_BRIGHT_EVENT: Color = Color(0x1F1F_1FFF);
const TEXT_ON_DARK_CALENDAR: Color = Color(0x1313_14FF);
const TEXT_ON_DEEP_EVENT: Color = Color(0xE3E3_E3FF);

/// On a light Calendar, an event that is brighter than this gets dark text.
const BRIGHT_EVENT: f64 = 0.65;
/// On a dark Calendar, an event that is darker than this gets light text.
const DEEP_EVENT: f64 = 0.35;

/// How much of its color an event keeps.
const PAST_WEIGHT_LIGHT: f64 = 0.3;
const PAST_WEIGHT_DARK: f64 = 0.5;
const OUTSIDE_MONTH_WEIGHT: f64 = 0.25;

/// Under this luminance of the background, a status badge uses the weights for a dark theme.
const DARK_BADGE_SURFACE: f64 = 0.45;
const BADGE_CONTRAST: f64 = 4.5;

/// The background and the text of an event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventColors {
    pub background: Color,
    pub text: Color,
}

impl Theme {
    /// The colors of an event. An unknown slot gets the fallback color.
    pub fn event(&self, slot: Option<usize>) -> EventColors {
        let background = slot
            .and_then(|slot| self.event_palette.get(slot))
            .copied()
            .unwrap_or(self.event_palette[FALLBACK_SLOT]);
        self.with_text(background)
    }

    /// The dimmed colors of an event in the past.
    pub fn past_event(&self, slot: Option<usize>) -> EventColors {
        self.dimmed(
            slot,
            if self.is_calendar_dark {
                PAST_WEIGHT_DARK
            } else {
                PAST_WEIGHT_LIGHT
            },
        )
    }

    /// The dimmed colors of an event in a day cell of the next or the last month.
    pub fn outside_month_event(&self, slot: Option<usize>) -> EventColors {
        self.dimmed(slot, OUTSIDE_MONTH_WEIGHT)
    }

    /// The colors of the badge of a project status.
    pub fn status_badge(&self, slot: Option<usize>) -> EventColors {
        let (canvas, ink) = (self.tokens.background, self.tokens.foreground);
        let color = self.event(slot).background;
        let (background_weight, text_weight) = if canvas.luminance() < DARK_BADGE_SURFACE {
            (0.48, 0.22)
        } else {
            (0.18, 0.28)
        };
        let background = color.mix(canvas, background_weight);
        EventColors {
            background,
            text: background.readable_foreground(color.mix(ink, text_weight), ink, BADGE_CONTRAST),
        }
    }

    fn dimmed(&self, slot: Option<usize>, weight: f64) -> EventColors {
        let color = self.event(slot).background;
        self.with_text(color.mix(self.blend_canvas, weight))
    }

    fn with_text(&self, background: Color) -> EventColors {
        // The palette is tuned to this luminance of the encoded channels, and not to the one of WCAG.
        let [r, g, b, _] = background.channels().map(f64::from);
        let luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        let text = match self.is_calendar_dark {
            true if luminance < DEEP_EVENT => TEXT_ON_DEEP_EVENT,
            true => TEXT_ON_DARK_CALENDAR,
            false if luminance > BRIGHT_EVENT => TEXT_ON_BRIGHT_EVENT,
            false => TEXT_ON_LIGHT_CALENDAR,
        };
        EventColors { background, text }
    }
}
