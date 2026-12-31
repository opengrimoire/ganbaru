//! Chat persistence, orchestration, runtime, and workspace services.

#![deny(clippy::undocumented_unsafe_blocks)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(feature = "native-runtime")]
pub mod agent_runs;
pub mod attachment_files;
#[cfg(feature = "native-runtime")]
pub mod checkpoints;
#[cfg(feature = "native-runtime")]
pub mod composer;
pub mod coordination;
pub mod credentials;
pub mod derived_keys;
#[cfg(feature = "native-runtime")]
pub mod driver_operations;
#[cfg(feature = "test-support")]
pub mod fake_driver;
#[cfg(feature = "native-runtime")]
pub mod git;
pub mod ids;
#[cfg(feature = "native-runtime")]
pub mod ingestion;
pub mod local_participant;
pub mod project_defaults;
pub mod provider_status;
pub mod published_author;
pub mod repository;
#[cfg(feature = "native-runtime")]
pub mod review_engine;
#[cfg(feature = "native-runtime")]
pub mod runtime;
pub mod scheduling;
#[cfg(feature = "native-runtime")]
pub mod source_control;
pub mod state;
pub mod sync_effects;
pub mod timeline;
pub mod usage_counters;
pub mod usage_summaries;
#[cfg(feature = "native-runtime")]
pub mod workspace;

pub use ganbaru_chat_contracts::{config, events, models};

#[cfg(feature = "native-runtime")]
pub use ganbaru_chat_providers as providers;
#[cfg(feature = "native-runtime")]
pub use ganbaru_chat_providers::process;
