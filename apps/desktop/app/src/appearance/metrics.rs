//! Sizes of the app in logical pixels. The names and values come from `app.css` and
//! `ui-foundations.css` of the Tauri client, at its font size of 15 pixels for one `rem`.

/// The family name inside the included font file.
pub const FONT_FAMILY: &str = "Inter Variable";

/// One `rem`, which every relative size of GPUI uses.
pub const REM: f32 = 15.0;

/// Line width of an icon, in units of a 24 pixel icon.
pub const ICON_STROKE: f32 = 1.6;
