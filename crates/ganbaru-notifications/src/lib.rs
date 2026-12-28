//! Rules of system notifications that need no window and no platform API: what an Android phone
//! announces, and the text, open targets, and replacement of desktop notifications.
//!
//! The app shows the notifications, plays their sounds, and opens windows.

pub mod phone;
pub mod replacing;
pub mod targets;
pub mod text;
