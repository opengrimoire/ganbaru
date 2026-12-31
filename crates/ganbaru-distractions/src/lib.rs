//! Distraction blocker domain independent of Tauri and the WebView: wire contracts, desktop
//! application name rules and protected applications, usage limit budgets, usage sample
//! normalization, evidence-bounded elapsed accounting, statistics of usage and block history, the
//! app lists phones share, and the vault's rules in SQLite.
//! Callers own observation, enforcement, close authorization, state files, and the device spool.

pub mod accounting;
pub mod app_categories;
pub mod config;
pub mod contracts;
pub mod device_apps;
pub mod limits;
pub mod rules;
pub mod statistics;
pub mod usage;

#[cfg(test)]
mod test_support {
    /// Runs one async test body on a current-thread Tokio runtime.
    pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create distractions test runtime")
            .block_on(future)
    }
}
