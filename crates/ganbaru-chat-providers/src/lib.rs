//! Provider processes, transports, drivers, event sinks, and registry.

#![deny(clippy::undocumented_unsafe_blocks)]
#![deny(unsafe_op_in_unsafe_fn)]

pub(crate) use ganbaru_chat_contracts::{events, models};

pub mod executable_search;
mod probe_directory;
pub mod process;

mod acp;
pub mod agent_preferences;
mod claude;
mod cli_changelog;
mod cli_install;
pub mod cli_updates;
mod codex;
mod confinement;
mod driver;
mod family;
mod home_identity;
mod host_path;
mod live_session;
mod opencode;
mod registry;
#[cfg(test)]
mod replay;
mod response_map;
pub mod runtime_review;
mod unsupported;

pub use cli_install::{InstallRoots, installer_executable_directories};
pub use driver::*;
pub use family::{allows_unattended_starts, executable_aliases};
pub use ganbaru_chat_contracts::models::ProviderAuthoritySupport;
pub use home_identity::provider_home_identity;
pub use host_path::{host_variable, search_path};
pub use registry::ProviderDriverRegistry;
pub use unsupported::*;

#[cfg(test)]
pub(crate) fn test_block_on<F>(future: F) -> F::Output
where
    F: std::future::Future,
{
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("provider test runtime must start")
        .block_on(future)
}
