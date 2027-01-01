//! The built-in themes and the color math that runs while the app draws.
//!
//! TypeScript owns the values: `apps/client/src/lib/desktop-fixtures/` writes the table of this
//! crate and the fixtures of its tests.

mod color;
mod events;
#[rustfmt::skip]
mod generated;
#[cfg(test)]
mod tests;

pub use color::Color;
pub use events::EventColors;
pub use generated::{BUILT_IN_THEMES, FALLBACK_SLOT, Tokens};

/// How many event colors a theme has. An event stores the slot and not the color.
pub const PALETTE_SIZE: usize = 32;

/// A theme that ships with the app.
#[derive(Debug)]
pub struct Theme {
    /// The stable id, which the appearance preference stores.
    pub id: &'static str,
    /// Whether the app background is dark.
    pub is_dark: bool,
    /// Whether the Calendar background is dark, which decides the text of an event.
    pub is_calendar_dark: bool,
    pub tokens: Tokens,
    pub event_palette: [Color; PALETTE_SIZE],
    /// The background that a dimmed event color moves toward.
    pub blend_canvas: Color,
}

impl Theme {
    /// The built-in theme with this id.
    pub fn by_id(id: &str) -> Option<&'static Self> {
        BUILT_IN_THEMES.iter().find(|theme| theme.id == id)
    }
}
