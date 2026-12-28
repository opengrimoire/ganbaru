//! What sync, contacts, and collaboration share: the contexts their services take, the traits a
//! host implements for them, and their background loops. These modules name no window system; a
//! host builds [`context::Collaboration`] once and keeps it for the life of the process.

pub(crate) mod background;
pub(crate) mod context;
pub(crate) mod handles;
pub(crate) mod host;
pub(crate) mod vault_copies;

pub(crate) use context::{Collaboration, PeersStore, SyncServices};
