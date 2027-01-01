#![deny(clippy::undocumented_unsafe_blocks)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(desktop)]
mod app_windows;
#[cfg(desktop)]
mod benchmark;
mod calendar;
mod chat;
#[cfg(desktop)]
mod close_requests;
mod collaboration;
mod contacts;
mod db;
mod dictation;
mod distractions;
#[cfg(desktop)]
mod file_drops;
#[cfg(all(test, desktop))]
mod first_use_contracts;
// Desktop test builds compile it with the mobile runtime root, which registers its commands.
#[cfg(any(mobile, all(test, desktop)))]
#[cfg_attr(not(mobile), allow(dead_code))]
mod mobile_updates;
mod music;
#[cfg(desktop)]
mod native_dialogs;
mod navigation;
#[cfg(desktop)]
mod navigation_guard;
mod notes;
mod notifications;
mod people;
mod pomodoro;
mod profile_images;
mod projects;
mod quick_notes;
#[cfg(all(test, desktop))]
mod scale_guards;
mod sync;
#[cfg(desktop)]
mod system_command;
mod themes;
#[cfg(desktop)]
mod tray;
#[cfg(desktop)]
mod updates;
mod vault;
#[cfg(any(mobile, test))]
mod view_snapshot;
#[cfg(desktop)]
mod web_process_recovery;

mod runtime;

pub use runtime::run;
