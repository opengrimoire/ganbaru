//! The Focus owner of one open vault.
//!
//! [`FocusService`] is the handle to one serialized owner. The owner executes Focus commands,
//! wakes at phase deadlines, recovers after a suspend or a restart, and delivers each committed
//! phase to the domains and screens that follow it. The host supplies the vault, the
//! [`FocusSurroundings`] with every window, sound, and platform call, and the [`FocusNeighbors`]
//! that follow the phase, so this crate has no window toolkit. A host pauses the owner before it replaces the vault and resumes it afterwards.

pub mod device_activity;
#[cfg(desktop)]
pub mod idle;
#[cfg(desktop)]
pub mod overlay;
mod runtime;
mod surroundings;
#[cfg(desktop)]
pub mod system_command;
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub mod test_support;

pub use runtime::*;
pub use surroundings::*;
