//! iCalendar (RFC 5545) reading: content lines, typed values, event projection, and preserved source components.
//!
//! Files are untrusted. The reader bounds line length, nesting, counts, and inline attachments before
//! it builds a tree, and malformed input becomes a typed warning or an error, never a panic.

mod component;
mod import_file;
mod import_payload;
mod jcal;
mod number;
mod preserve;
mod project;
mod reader;
mod recur;
mod time;
mod values;
mod warnings;
mod zones;

pub use import_file::{IcsFileImport, IcsSourceKind, ImportedCalendar, import_ics};
pub use warnings::IcsWarning;

#[cfg(test)]
mod tests;
