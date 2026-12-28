//! Access to the active Ganbaru vault without a user interface runtime.
//!
//! The crate owns the device-local app state that names the active vault, the vault lock, the
//! database pools and their connection gate, preferences, the managed write fence, and the order
//! in which native owners pause and resume around a vault transition. It also owns the platform
//! key that seals private key files and the stable device id.
//!
//! A service receives a [`access::VaultAccess`] and opens a pool for each operation. A stored pool
//! would keep a vault open that a transition already closed.

pub mod access;
pub mod chat_device_state;
pub mod db;
pub mod identity_guard;
pub mod job_timer;
pub mod journal_file;
pub mod key_protection;
pub mod music_path_grants;
pub mod participants;
pub mod preferences;
pub mod process_managers;
pub mod quiescence;
pub mod rollbacks;
pub mod runtime_lifecycle;
mod state;
mod sync_state;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod transition_order;
pub mod transitions;
pub mod vault_lock;
pub mod write_fence;

pub use state::*;
