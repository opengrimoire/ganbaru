//! Chat services of a Ganbaru host. Desktop hosts native provider execution and workspace
//! integrations; mobile exposes provider-free channels, coordination, and preferences.
//!
//! A host builds [`context::AgentRuns`] once and passes its narrower contexts to the services.

#[cfg(desktop)]
pub mod acp_registry;
pub mod attachment_commands;
pub mod authority_epoch;
#[cfg(desktop)]
pub mod background;
pub mod channels;
#[cfg(desktop)]
pub mod checkpoint_commands;
#[cfg(desktop)]
pub mod checkpoints;
#[cfg(desktop)]
pub(crate) mod cleanup_service;
pub(crate) mod command_support;
pub(crate) mod configuration;
pub mod conflicts;
pub mod context;
#[cfg(desktop)]
pub mod credentials;
#[cfg(desktop)]
mod deleted_runs;
pub mod device_state;
#[cfg(desktop)]
pub mod diagnostics_commands;
#[cfg(desktop)]
pub mod drafts;
#[cfg(desktop)]
pub mod execution_environment;
#[cfg(desktop)]
pub mod git;
#[cfg(desktop)]
pub mod ingestion;
#[cfg(desktop)]
pub(crate) mod interaction;
#[cfg(desktop)]
pub mod interaction_commands;
#[cfg(desktop)]
pub mod internal_mcp;
#[cfg(desktop)]
mod internal_mcp_tools;
pub mod live_execution;
pub mod organization;
pub mod private_standing;
pub mod project_deletion;
pub mod provenance;
#[cfg(desktop)]
pub mod provider_files;
#[cfg(desktop)]
pub(crate) mod provider_status;
#[cfg(desktop)]
pub mod provider_updates;
pub mod quiet_periods;
#[cfg(desktop)]
pub mod restore_commands;
#[cfg(desktop)]
pub mod review;
#[cfg(desktop)]
pub(crate) mod revocation;
#[cfg(desktop)]
pub mod scheduled_dispatch;
#[cfg(desktop)]
pub mod scratch;
#[cfg(desktop)]
pub mod secrets;
#[cfg(desktop)]
pub(crate) mod send;
#[cfg(desktop)]
pub mod send_commands;
#[cfg(desktop)]
pub mod settings;
#[cfg(desktop)]
pub mod settings_commands;
pub(crate) mod shared_authors;
#[cfg(desktop)]
pub mod source_control;
pub mod space_guard;
pub mod sync;
#[cfg(desktop)]
pub mod terminal;
#[cfg(desktop)]
pub mod terminal_commands;
#[cfg(desktop)]
pub mod threads;
#[cfg(desktop)]
pub(crate) mod turns;
pub mod usage_summaries;
#[cfg(desktop)]
pub mod working_markdown;
#[cfg(desktop)]
pub mod workspace;
// Mobile registers provider-free settings under the same command path as desktop.
#[cfg(mobile)]
pub mod settings_commands_mobile;
#[cfg(mobile)]
pub use settings_commands_mobile as settings_commands;

#[cfg(all(any(test, feature = "test-support"), desktop))]
pub mod test_support;
#[cfg(all(test, desktop))]
mod tests;
