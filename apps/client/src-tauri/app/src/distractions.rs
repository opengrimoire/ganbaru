//! The app around the distraction owner of `ganbaru-distractions-services`: rule and settings
//! commands, the statistics command, the owner lookup, and the installation of the bundled browser
//! extension.

#[cfg(desktop)]
pub mod commands;
#[cfg(desktop)]
pub mod extension_install;
pub(crate) mod handles;
#[cfg(any(test, mobile))]
pub mod mobile_commands;
pub mod rule_commands;
pub mod statistics_commands;
