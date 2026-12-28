//! Backup, restore, and replacement of the active vault, and the vault copies that sync receives.
//!
//! Every path that replaces a vault folder shares one swap journal, so an interrupted replacement
//! recovers the same way whichever operation began it.

pub mod automatic_backup;
pub mod backup;
pub mod backup_keys;
pub mod context;
pub mod database_rollback;
pub mod encrypted_backup;
pub mod kept_folders;
pub mod replaced_vaults;
pub mod vault_copies;

pub use context::VaultBackups;
