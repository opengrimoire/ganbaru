//! Pure rules for repeating scheduled messages and device quiet periods.
//!
//! Recurrences resolve wall-clock times through `ganbaru-civil-time`, so a fixed local time keeps
//! posting across daylight saving transitions. Quiet periods are evaluated against a local time
//! the caller captured once, together with the device's Focus state, and never read a clock.

use ganbaru_chat_contracts::quiet_periods::ALL_WEEKDAYS_MASK;
use ganbaru_sync_contracts::chat_recurrence;

pub mod quiet_periods;
pub mod recurrence;

pub use ganbaru_chat_contracts::quiet_periods::{QuietPeriodPreferences, QuietWindow, WeekdaySet};
pub use quiet_periods::{
    FocusQuiet, MAX_QUIET_WINDOWS, QuietPeriodError, QuietPeriodState, QuietReason,
    evaluate_quiet_period, validate_quiet_preferences,
};
pub use recurrence::{
    MAX_RECURRENCE_INTERVAL_MINUTES, MAX_RECURRING_SCHEDULES_PER_CHANNEL,
    MIN_RECURRENCE_INTERVAL_MINUTES, MISSED_OCCURRENCE_GRACE_MINUTES, QuietPolicy, RecurrenceError,
    RecurrenceRule, RecurrenceSpec, next_occurrence, occurrence_key, validate_recurrence,
    validate_rule,
};

/// Last minute of a local day, counted from midnight.
pub const LAST_MINUTE_OF_DAY: u16 = chat_recurrence::LAST_LOCAL_MINUTE;

/// A stored weekday set and a replicated recurrence read the same bits.
const _: () = assert!(ALL_WEEKDAYS_MASK == chat_recurrence::ALL_WEEKDAYS_MASK);
