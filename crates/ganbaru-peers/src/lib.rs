//! Everything between the devices of a person and between people: sync, contacts, and
//! collaboration. A host supplies what only it can do through the traits of [`host`] and
//! [`vault_copies`], builds [`context::Collaboration`] once, and keeps it for the life of the
//! process. The crate names no window system.

pub mod background;
pub mod collaboration;
pub mod contacts;
pub mod context;
pub mod host;
pub mod sync;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod vault_copies;

pub use context::{Collaboration, PeersStore, SyncServices};
