//! The encrypted relay a server with a full copy runs beside itself, so that people outside the
//! vault can reach shared spaces and mailboxes without reaching the process that holds the
//! vault's keys.
//!
//! The anchor starts its own binary again with [`COMMAND`] and hands over a bound listener and a
//! control socket, see [`spawn`]. The child confines itself with Landlock and seccomp before it
//! reads a byte or starts a thread, see [`confine`], and only then runs the ordinary relay over
//! its own directory. Without confinement there is no companion.
//!
//! Each side treats the other end of the control socket as input to check: [`control`] holds
//! small messages of a bounded size. The anchor never opens a file the companion can write.

pub mod child;
pub mod confine;
pub mod control;
pub mod spawn;
pub mod supervisor;
mod syscalls;

pub use child::run;
pub use confine::{Handles, Rights};
pub use control::{FromCompanion, Refusal, ToCompanion, VaultClaimant};
pub use spawn::{Started, start};
pub use supervisor::{Followed, Reason, Settings, Supervision, Supervisor, supervise};

/// The command line argument that starts the companion. It is not part of the documented usage,
/// because only the anchor starts one.
pub const COMMAND: &str = "companion-process";
