//! Typed warnings of the iCalendar reader and the English text kept as diagnostics.

use std::fmt;

use serde::ser::{Serialize, SerializeStruct, Serializer};

use super::reader::{
    MAX_COMPONENT_COUNT, MAX_INLINE_BINARY_CHARS, MAX_NESTING_DEPTH, MAX_PROPERTY_COUNT,
    MAX_UNFOLDED_LINE_CHARS,
};

/// A part of an iCalendar file that was refused, skipped, or changed while reading it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum IcsWarning {
    /// The file starts with a folded continuation line.
    ContinuationWithoutLine,
    /// One unfolded content line is over the length limit.
    LineTooLong,
    /// The file has more components than the limit.
    TooManyComponents,
    /// A component is nested deeper than the limit.
    NestingTooDeep,
    /// The file has more properties than the limit.
    TooManyProperties,
    /// An inline attachment is over the length limit.
    InlineBinaryTooLarge,
    /// The text is not readable as iCalendar.
    Malformed(String),
    /// The file has no single root that holds a `VCALENDAR`.
    MissingCalendar,
    /// A `VEVENT` has no UID.
    MissingUid,
    /// Several master `VEVENT` components share one UID.
    DuplicateUid(String),
    /// An instance names a UID without a master `VEVENT`.
    InstanceWithoutMaster(String),
    /// A TZID is not a known zone, so UTC is used.
    UnknownTimezone(String),
    /// An instance of this title has no positive duration, so it uses the series duration.
    InstanceWithoutDuration(String),
    /// A repeating alarm keeps only its first trigger.
    AlarmRepeatDropped,
}

impl IcsWarning {
    /// Stable identifier for the message catalog.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ContinuationWithoutLine => "continuation-without-line",
            Self::LineTooLong => "line-too-long",
            Self::TooManyComponents => "too-many-components",
            Self::NestingTooDeep => "nesting-too-deep",
            Self::TooManyProperties => "too-many-properties",
            Self::InlineBinaryTooLarge => "inline-binary-too-large",
            Self::Malformed(_) => "malformed",
            Self::MissingCalendar => "missing-calendar",
            Self::MissingUid => "missing-uid",
            Self::DuplicateUid(_) => "duplicate-uid",
            Self::InstanceWithoutMaster(_) => "instance-without-master",
            Self::UnknownTimezone(_) => "unknown-timezone",
            Self::InstanceWithoutDuration(_) => "instance-without-duration",
            Self::AlarmRepeatDropped => "alarm-repeat-dropped",
        }
    }
}

impl fmt::Display for IcsWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContinuationWithoutLine => {
                f.write_str("iCalendar import has a folded continuation before any content line.")
            }
            Self::LineTooLong => write!(
                f,
                "iCalendar import exceeds the unfolded line limit of {MAX_UNFOLDED_LINE_CHARS} characters."
            ),
            Self::TooManyComponents => write!(
                f,
                "iCalendar import exceeds the component limit of {MAX_COMPONENT_COUNT}."
            ),
            Self::NestingTooDeep => write!(
                f,
                "iCalendar import exceeds the component nesting limit of {MAX_NESTING_DEPTH}."
            ),
            Self::TooManyProperties => write!(
                f,
                "iCalendar import exceeds the property limit of {MAX_PROPERTY_COUNT}."
            ),
            Self::InlineBinaryTooLarge => write!(
                f,
                "iCalendar import exceeds the inline binary attachment limit of {MAX_INLINE_BINARY_CHARS} characters."
            ),
            Self::Malformed(reason) => write!(f, "Failed to parse .ics file: {reason}"),
            Self::MissingCalendar => f.write_str("No VCALENDAR component found in .ics file."),
            Self::MissingUid => f.write_str("VEVENT missing UID; skipped."),
            Self::DuplicateUid(uid) => write!(
                f,
                "Duplicate UID {uid}; kept the newest master VEVENT revision."
            ),
            Self::InstanceWithoutMaster(uid) => write!(
                f,
                "Override for UID {uid} has no matching master VEVENT; skipped."
            ),
            Self::UnknownTimezone(tzid) => {
                write!(f, "Unknown timezone \"{tzid}\", falling back to UTC.")
            }
            Self::InstanceWithoutDuration(title) => write!(
                f,
                "An instance of \"{title}\" has no positive duration; it uses the series duration."
            ),
            Self::AlarmRepeatDropped => f.write_str(
                "VALARM REPEAT and DURATION dropped on import (not represented in schema).",
            ),
        }
    }
}

impl Serialize for IcsWarning {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("IcsWarning", 2)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

/// Warnings in the order they were found.
///
/// Zone, duration, and alarm warnings are reported once per distinct text.
#[derive(Debug, Default)]
pub(super) struct WarningLog {
    entries: Vec<IcsWarning>,
    reported: std::collections::HashSet<IcsWarning>,
}

impl WarningLog {
    /// Adds a warning, repeating an equal earlier one.
    pub(super) fn push(&mut self, warning: IcsWarning) {
        self.entries.push(warning);
    }

    /// Adds a warning unless an equal one was added this way.
    pub(super) fn push_once(&mut self, warning: IcsWarning) {
        if self.reported.insert(warning.clone()) {
            self.entries.push(warning);
        }
    }

    pub(super) fn into_entries(self) -> Vec<IcsWarning> {
        self.entries
    }
}
