//! Concurrent sync of the active vault: the service that seals local changes and exchanges with
//! the hub, the paired transport, and the recovery offers and device names the frontend shows.
//! Replica access, the local writer, carry-forward, and the exchange live in
//! `ganbaru-sync-replica`. A pass runs through a host, so the app and a headless pass without a
//! Tauri runtime share it.

#[cfg(desktop)]
pub(crate) mod anchor_server;
mod authority;
#[cfg(any(mobile, test))]
mod background_changes;
#[cfg(any(mobile, test))]
pub(crate) mod chat_live;
pub(crate) mod commands;
#[cfg(desktop)]
pub(crate) mod companion;
pub(crate) mod connectivity;
mod contests;
pub(crate) mod domains;
#[cfg(any(target_os = "android", test))]
pub(crate) mod headless;
pub(crate) mod host;
pub(crate) mod lan;
mod recovery;
mod recovery_kit;
pub(crate) mod server;
pub(crate) mod server_join;
mod service;
mod status;
mod transport;
mod vault_assets;

pub(crate) use ganbaru_sync_replica::hub;
pub(crate) use ganbaru_sync_replica::service::discovery_keys;
use ganbaru_sync_replica::service::peers;
use ganbaru_sync_replica::{assets, writer};

pub(crate) use authority::personal_authorization;
#[cfg(target_os = "linux")]
pub(crate) use connectivity::firewall::changed as firewall_changed;
pub(crate) use ganbaru_sync_replica::now_ms;
#[cfg(test)]
pub(crate) use host::JOINED_COPY_MISMATCH;
pub(crate) use host::{
    AnsweredKitKeys, CopyProof, JoinedKeys, RECOVERY_KIT_MISMATCH, RecoveredCopyError,
    RecoveryBinding, verify_recovered_copy,
};
pub(crate) use host::{CharterTrust, pinned_trust, prepare_staged_copy, rebuild_staged_vault};
pub(crate) use peers::reported_members;
#[cfg(desktop)]
pub(crate) use server::{SyncServerError, VaultRelay, ensure_syncing, vault_relay};
#[cfg(target_os = "android")]
pub(crate) use service::headless_pass;
#[cfg(all(test, desktop))]
pub(crate) use service::headless_tests::idle as idle_ledger;
pub(crate) use service::{
    SyncRuntime, bootstrap_coordinator_allowed, bootstrap_members, ensure_device_key,
    member_admission_source, member_hub, peer_hints, quiesced_sync, read_peer_book,
    release_runtime_handle, resume_after_vault_replacement, seal_quiesced, setup,
    stop_for_vault_replacement, sync_files,
};
#[cfg(desktop)]
pub(crate) use service::{
    accepting_device_keys, enrollment_sealer, ensure_admin_key, ensure_space_admin_key,
    log_admission_source, quarantined_devices, stored_admin_key, sync_hub,
};
pub(crate) use status::SyncSubscribers;
#[cfg(desktop)]
pub(crate) use status::emit_applied;
#[cfg(mobile)]
pub(crate) use status::emit_collaboration;
