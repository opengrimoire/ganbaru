//! What a Focus overlay shows and when it may open or close, without the windows that show it.

pub mod screensaver;
#[cfg(target_os = "linux")]
pub mod shortcuts;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// What the overlay tells the user.
pub enum OverlayVisualState {
    Idle,
    IdleFailed,
    BreakCountdown,
    BreakFinished,
    EventFinished,
    DayComplete,
    WorkweekComplete,
}

/// An opaque color of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl OverlayVisualState {
    /// Reads the id that windows and events carry.
    pub fn from_id(id: &str) -> Result<Self, String> {
        match id {
            "idle" => Ok(Self::Idle),
            "idle_failed" => Ok(Self::IdleFailed),
            "break_countdown" => Ok(Self::BreakCountdown),
            "break_finished" => Ok(Self::BreakFinished),
            "event_finished" => Ok(Self::EventFinished),
            "day_complete" => Ok(Self::DayComplete),
            "workweek_complete" => Ok(Self::WorkweekComplete),
            _ => Err(format!("unknown pomodoro overlay state: {id}")),
        }
    }

    /// The id that windows and events carry.
    pub fn id(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::IdleFailed => "idle_failed",
            Self::BreakCountdown => "break_countdown",
            Self::BreakFinished => "break_finished",
            Self::EventFinished => "event_finished",
            Self::DayComplete => "day_complete",
            Self::WorkweekComplete => "workweek_complete",
        }
    }

    /// The color behind the whole overlay.
    pub fn background_color(self) -> OverlayColor {
        match self {
            Self::Idle | Self::IdleFailed => OverlayColor {
                red: 0xA3,
                green: 0x37,
                blue: 0x28,
            },
            Self::BreakCountdown => OverlayColor {
                red: 0x03,
                green: 0x5B,
                blue: 0x33,
            },
            Self::BreakFinished => OverlayColor {
                red: 0xEE,
                green: 0xBA,
                blue: 0x04,
            },
            Self::EventFinished => OverlayColor {
                red: 0x0E,
                green: 0x74,
                blue: 0x90,
            },
            Self::DayComplete => OverlayColor {
                red: 0xEE,
                green: 0xBA,
                blue: 0x04,
            },
            Self::WorkweekComplete => OverlayColor {
                red: 0x1D,
                green: 0x4E,
                blue: 0xD8,
            },
        }
    }
}

/// Overlay lifecycle: `Closed` and `Open` alternate until `ShutDown`, which is terminal and
/// refuses every later overlay.
pub enum OverlayLifecycle<S> {
    Closed,
    Open(Box<S>),
    ShutDown,
}

impl<S> OverlayLifecycle<S> {
    /// The open session.
    pub fn session(&self) -> Option<&S> {
        match self {
            Self::Open(session) => Some(session),
            Self::Closed | Self::ShutDown => None,
        }
    }

    /// The open session, to change it.
    pub fn session_mut(&mut self) -> Option<&mut S> {
        match self {
            Self::Open(session) => Some(session),
            Self::Closed | Self::ShutDown => None,
        }
    }

    /// Takes the open session and leaves `Closed`, or `ShutDown` when `shut_down` is set or the
    /// lifecycle already ended.
    pub fn close(&mut self, shut_down: bool) -> Option<S> {
        let next = if shut_down || matches!(self, Self::ShutDown) {
            Self::ShutDown
        } else {
            Self::Closed
        };
        match std::mem::replace(self, next) {
            Self::Open(session) => Some(*session),
            Self::Closed | Self::ShutDown => None,
        }
    }
}

/// The completion surface that a window was opened for, which it may dismiss.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompletionScope {
    vault_generation: u64,
    run_id: String,
    segment_id: String,
}

impl CompletionScope {
    /// Whether the open surface still belongs to this generation, run, and segment.
    pub fn matches_retained(
        &self,
        generation: u64,
        run_id: Option<&str>,
        segment_id: Option<&str>,
    ) -> bool {
        self.vault_generation > 0
            && self.vault_generation == generation
            && !self.run_id.is_empty()
            && self.run_id.len() <= 128
            && Some(self.run_id.as_str()) == run_id
            && !self.segment_id.is_empty()
            && self.segment_id.len() <= 128
            && Some(self.segment_id.as_str()) == segment_id
    }
}

/// The supported count of Escape presses that ends a break, where `None` turns it off.
pub fn normalize_break_end_esc_presses(value: Option<u32>) -> Option<u32> {
    match value {
        Some(1 | 3 | 10 | 20 | 50) => value,
        Some(_) => Some(10),
        None => None,
    }
}

/// The supported limit of break extensions, where `None` allows any number.
pub fn normalize_break_extension_limit(value: Option<u32>) -> Option<u32> {
    match value {
        Some(1 | 3 | 5 | 10 | 15) => value,
        Some(_) => Some(3),
        None => None,
    }
}

/// The state that a completion kind shows.
pub fn completion_visual_state_from_kind(kind: &str) -> Result<OverlayVisualState, String> {
    match kind {
        "event" => Ok(OverlayVisualState::EventFinished),
        "day" => Ok(OverlayVisualState::DayComplete),
        "workweek" => Ok(OverlayVisualState::WorkweekComplete),
        _ => Err(format!("unknown pomodoro completion kind: {kind}")),
    }
}

#[cfg(test)]
mod tests;
