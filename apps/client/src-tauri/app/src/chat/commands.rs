//! The Tauri commands of Chat. Each one hands its arguments to the service function of the same
//! name and returns what that function returns.

#[cfg(desktop)]
pub mod acp_registry;
pub mod attachment_commands;
pub mod channels;
#[cfg(desktop)]
pub mod checkpoint_commands;
pub mod conflicts;
#[cfg(desktop)]
pub mod diagnostics_commands;
#[cfg(desktop)]
pub mod drafts;
#[cfg(desktop)]
pub mod execution_environment;
#[cfg(desktop)]
pub mod git;
#[cfg(desktop)]
pub mod interaction_commands;
pub mod live_execution;
pub mod organization;
pub mod provenance;
#[cfg(desktop)]
pub mod provider_files;
#[cfg(desktop)]
pub mod provider_updates;
pub mod quiet_periods;
#[cfg(desktop)]
pub mod restore_commands;
#[cfg(desktop)]
pub mod review;
#[cfg(desktop)]
pub mod scratch;
#[cfg(desktop)]
pub mod secrets;
#[cfg(desktop)]
pub mod send_commands;
#[cfg(desktop)]
pub mod settings_commands;
// Mobile registers provider-free settings under the same command path as desktop.
#[cfg(mobile)]
pub mod settings_commands_mobile;
#[cfg(mobile)]
pub use settings_commands_mobile as settings_commands;
#[cfg(desktop)]
pub mod source_control;
#[cfg(desktop)]
pub mod terminal_commands;
#[cfg(desktop)]
pub mod threads;
pub mod usage_summaries;
#[cfg(desktop)]
pub mod working_markdown;
#[cfg(desktop)]
pub mod workspace;
