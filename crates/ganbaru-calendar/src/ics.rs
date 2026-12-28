//! iCalendar (RFC 5545) reading and writing: content lines, typed values, event
//! projection, and preserved source components.
//!
//! Files are untrusted. The reader bounds line length, nesting, counts, and inline attachments before
//! it builds a tree, and malformed input becomes a typed warning or an error, never a panic.

mod component;
mod export;
mod import_file;
mod import_payload;
mod jcal;
mod merge;
mod number;
mod picked_files;
mod preserve;
mod project;
mod reader;
mod recur;
mod stored_rule;
mod time;
mod values;
mod warnings;
mod write;
mod zones;

pub use export::{IcsExport, export_ics};
pub use import_file::{IcsFileImport, IcsSourceKind, ImportedCalendar, import_ics};
pub use picked_files::{
    ICS_PLAIN_MAX_BYTES, IcsFile, PickedIcsFile, PickedIcsFiles, read_ics_import,
};
pub use warnings::IcsWarning;

#[cfg(test)]
mod tests;
