//! SQLite access for the person's collaboration records in `collaboration_records`: issued
//! invitations and codes, received invitations, and joins of shared spaces.
//!
//! The rows replicate in the personal space. A save writes only rows whose state outranks the
//! stored one and never rewrites a written-once record, and a concurrent write by another device
//! of the person merges by the same rank; a reload decodes every row under the collaboration crate's
//! bounds before it is trusted. The join service owns the queries, so a join confirmation can
//! save its record in the transaction that clears the space's join gate.

#[cfg_attr(
    mobile,
    expect(unused_imports, reason = "only the desktop mailbox pass calls them")
)]
pub(crate) use ganbaru_sync_replica::service::join::{load_records as load, save_records as save};
