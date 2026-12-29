//! Runtime authority the app publishes for distraction blocking and the one rule that decides
//! whether it enforces phase blocking.
//!
//! The app writes [`DistractionsRuntimeState`] to the device-local `distractions-state.json` file
//! from committed Focus execution. Desktop close authorization in the app and the Chromium native
//! messaging host both read that file through [`DistractionsRuntimeState::parse`] and decide with
//! [`RuntimeAuthority::enforces_blocking`], so the two can never disagree. The crate has few
//! dependencies so the browser host stays small. Freshness bounds and the `enabled` switches stay
//! with each reader. [`spool`] holds the schema of the device-local spool both of them write, and
//! [`website_categories`] decides which sites a category covers for both of them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod spool;
pub mod website_categories;

#[cfg(test)]
mod tests;

/// Focus phase that carries blocking settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockingPhase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl BlockingPhase {
    /// Every phase, in Focus cycle order.
    pub const ALL: [Self; 3] = [Self::Focus, Self::ShortBreak, Self::LongBreak];

    /// Wire name used in the state file, browser host responses, and block events.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::ShortBreak => "short_break",
            Self::LongBreak => "long_break",
        }
    }
}

/// Why an accepted phase is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    /// The user paused the phase.
    Manual,
    /// Local activity stopped long enough for Focus to pause itself.
    Idle,
    /// The device suspended during the phase.
    Suspend,
}

impl PauseReason {
    /// Every pause reason.
    pub const ALL: [Self; 3] = [Self::Manual, Self::Idle, Self::Suspend];

    /// Wire name used in the state file and browser host responses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Idle => "idle",
            Self::Suspend => "suspend",
        }
    }

    /// Strict pauses keep blocking regardless of the pause setting: an idle or suspended phase was
    /// not paused by a decision of the user.
    pub fn is_strict(self) -> bool {
        matches!(self, Self::Idle | Self::Suspend)
    }

    /// Whether the `pauseDuringFocusPause` setting lifts phase blocking during this pause: only a pause
    /// the user chose, since strict pauses keep blocking.
    pub fn lifts_phase_blocking(self) -> bool {
        !self.is_strict()
    }

    /// Phase recorded on a block event while the phase is paused for this reason.
    pub fn block_event_phase(self) -> &'static str {
        match self {
            Self::Manual => "manual_pause",
            Self::Idle => "idle_pause",
            Self::Suspend => "suspend_pause",
        }
    }
}

/// Time of an accepted phase, as facts that stay true until Focus execution changes. A reader can
/// count down from them at any moment, however long ago the state was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PhaseClock {
    /// The phase runs until this epoch millisecond.
    Running { ends_at_ms: i64 },
    /// The phase holds its remaining time.
    Paused {
        reason: PauseReason,
        remaining_ms: i64,
    },
    /// The phase ended and its run waits for the user to continue. The phase keeps its blocking
    /// until then, so a finished break does not open blocked sites and apps by itself.
    Ended {},
}

impl PhaseClock {
    /// Milliseconds left at `now_ms`, never negative.
    pub fn remaining_ms_at(self, now_ms: i64) -> i64 {
        match self {
            Self::Running { ends_at_ms } => ends_at_ms.saturating_sub(now_ms).max(0),
            Self::Paused { remaining_ms, .. } => remaining_ms.max(0),
            Self::Ended {} => 0,
        }
    }
}

/// Accepted Focus phase that is running, paused, or ended with its run waiting for the user.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivePhase {
    pub phase: BlockingPhase,
    pub clock: PhaseClock,
    pub run_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub occurrence_id: Option<String>,
    /// Milliseconds the phase lasts in full, for progress display only. It can be shorter than the
    /// remaining time, and 0 means unknown.
    pub total_ms: i64,
}

impl ActivePhase {
    /// Why the phase is paused, or `None` while it runs or after it ended.
    pub fn pause_reason(&self) -> Option<PauseReason> {
        match self.clock {
            PhaseClock::Running { .. } | PhaseClock::Ended {} => None,
            PhaseClock::Paused { reason, .. } => Some(reason),
        }
    }

    /// Whether the phase is paused for any reason.
    pub fn is_paused(&self) -> bool {
        self.pause_reason().is_some()
    }

    /// Whether the phase ended and its run waits for the user.
    pub fn is_ended(&self) -> bool {
        matches!(self.clock, PhaseClock::Ended {})
    }
}

/// Whether accepted Focus execution currently has a phase.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum RuntimeAuthority {
    /// No accepted phase. Phase blocking never applies. The empty fields let serde reject phase
    /// data written next to this status.
    Inactive {},
    /// An accepted phase that is running, paused, or ended with its run waiting for the user.
    Active(ActivePhase),
}

impl RuntimeAuthority {
    /// The accepted phase, if any.
    pub fn active_phase(&self) -> Option<&ActivePhase> {
        match self {
            Self::Inactive {} => None,
            Self::Active(active) => Some(active),
        }
    }

    /// The single blocking rule shared by desktop close authorization and the browser host:
    /// an inactive state never blocks, a manual pause stops blocking when `pauseDuringFocusPause`
    /// is set, strict pauses keep blocking, and otherwise the phase's own setting decides. An ended
    /// phase that waits for the user decides like the running one.
    pub fn enforces_blocking(&self, settings: PhaseBlockingSettings) -> bool {
        let Some(active) = self.active_phase() else {
            return false;
        };
        let lifted = active
            .pause_reason()
            .is_some_and(PauseReason::lifts_phase_blocking);
        if lifted && settings.pause_during_focus_pause {
            return false;
        }
        settings.blocks_phase(active.phase)
    }

    /// Phase recorded on a block event, or `None` when no phase is active.
    pub fn block_event_phase(&self) -> Option<&'static str> {
        let active = self.active_phase()?;
        Some(match active.pause_reason() {
            Some(reason) => reason.block_event_phase(),
            None => active.phase.as_str(),
        })
    }
}

/// Phase blocking settings of one blocker surface. Desktop close authorization reads them from
/// `distractions.desktop`, the browser host from `distractions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseBlockingSettings {
    pub block_during_focus: bool,
    pub block_during_short_breaks: bool,
    pub block_during_long_breaks: bool,
    pub pause_during_focus_pause: bool,
}

impl Default for PhaseBlockingSettings {
    /// Every setting defaults on, matching rules that omit them.
    fn default() -> Self {
        Self {
            block_during_focus: true,
            block_during_short_breaks: true,
            block_during_long_breaks: true,
            pause_during_focus_pause: true,
        }
    }
}

impl PhaseBlockingSettings {
    /// Reads `blockDuringFocus`, `blockDuringShortBreaks`, `blockDuringLongBreaks`, and
    /// `pauseDuringFocusPause` from a rules object. A missing or non-boolean value is on.
    pub fn from_rules(rules: &Value) -> Self {
        let flag = |key: &str| rules.get(key).and_then(Value::as_bool).unwrap_or(true);
        Self {
            block_during_focus: flag("blockDuringFocus"),
            block_during_short_breaks: flag("blockDuringShortBreaks"),
            block_during_long_breaks: flag("blockDuringLongBreaks"),
            pause_during_focus_pause: flag("pauseDuringFocusPause"),
        }
    }

    /// Whether blocking applies during `phase` while it runs.
    pub fn blocks_phase(self, phase: BlockingPhase) -> bool {
        match phase {
            BlockingPhase::Focus => self.block_during_focus,
            BlockingPhase::ShortBreak => self.block_during_short_breaks,
            BlockingPhase::LongBreak => self.block_during_long_breaks,
        }
    }
}

/// Contents of `distractions-state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DistractionsRuntimeState {
    pub authority: RuntimeAuthority,
    /// RFC 3339 instant the state was written. Readers bound its age.
    pub updated_at: String,
    /// Epoch milliseconds after which the accepted phase no longer authorizes blocking.
    pub valid_until_ms: i64,
}

impl DistractionsRuntimeState {
    /// Parses and validates file contents. Any malformed or inconsistent file is an error, which
    /// readers treat as no runtime authority.
    pub fn parse(contents: &str) -> Result<Self, String> {
        let state: Self = serde_json::from_str(contents)
            .map_err(|error| format!("invalid distraction runtime state: {error}"))?;
        state.validate()?;
        Ok(state)
    }

    /// Checks the invariants serde cannot express.
    pub fn validate(&self) -> Result<(), String> {
        if self.updated_at.trim().is_empty() {
            return Err("updatedAt is required".into());
        }
        if self.valid_until_ms < 0 {
            return Err("validUntilMs must be non-negative".into());
        }
        if let Some(active) = self.authority.active_phase() {
            if active.run_id.trim().is_empty() {
                return Err("an active phase requires a run id".into());
            }
            let clock_ms = match active.clock {
                PhaseClock::Running { ends_at_ms } => ends_at_ms,
                PhaseClock::Paused { remaining_ms, .. } => remaining_ms,
                PhaseClock::Ended {} => 0,
            };
            if clock_ms < 0 {
                return Err("the phase clock must be non-negative".into());
            }
        }
        Ok(())
    }

    /// Whether the accepted phase validity has ended at `checked_at_ms`. A running phase also ends
    /// at its end instant; a paused phase keeps its remaining time, and an ended phase holds until
    /// the deadline.
    pub fn validity_expired(&self, checked_at_ms: i64) -> bool {
        if checked_at_ms >= self.valid_until_ms {
            return true;
        }
        self.authority.active_phase().is_some_and(|active| {
            matches!(active.clock, PhaseClock::Running { ends_at_ms } if checked_at_ms >= ends_at_ms)
        })
    }
}
