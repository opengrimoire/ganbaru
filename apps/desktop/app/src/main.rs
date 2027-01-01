//! Ganbaru desktop app drawn with GPUI.

mod admission;
mod backend;
mod launch;
mod platform;
mod refusal_window;
#[cfg(test)]
mod test_support;

use admission::Refusal;
use backend::Backend;
use gpui_kit::*;
use launch::Launch;
use platform::{AppFolders, KeyStores, QuietShell, Receivers};
use refusal_window::RefusalWindow;
use std::process::ExitCode;
use std::sync::Arc;

/// The root view of the main window.
struct MainWindow;

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0xffffff))
    }
}

fn main() -> ExitCode {
    ganbaru_chat_services::terminal::capture_launch_environment();
    ganbaru_host::process::install_default_tls_crypto_provider();
    ganbaru_host::process::select_credential_store();
    match start() {
        Ok(backend) => {
            let host = backend.host().clone();
            run(move |_| {
                host.start_timers();
                MainWindow
            });
            backend.finish();
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("{refusal}");
            run(move |_| RefusalWindow::new(refusal.to_string()));
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<Backend, Refusal> {
    let launch = Launch::parse(std::env::args_os().skip(1)).map_err(Refusal::Failed)?;
    let folders = AppFolders::of_this_user().map_err(Refusal::Failed)?;
    let keys = KeyStores::of_the_system(folders.config.clone());
    let receivers = Receivers {
        chat_events: Arc::new(ganbaru_chat_services::context::NoChatEvents),
        peers_events: Arc::new(QuietShell),
        peers_platform: Arc::new(QuietShell),
        prompts: Arc::new(ganbaru_chat_services::context::NoPrompts),
        backup_documents: Arc::new(QuietShell),
        quick_notes_changed: Arc::new(|| {}),
    };
    Backend::start(&folders, &launch.vault, keys, receivers)
}

/// Shows one window and returns when the person closed it.
fn run<V: Render + 'static>(build: impl FnOnce(&mut App) -> V + 'static) {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, move |_, cx| {
            let view = build(cx);
            cx.new(|_| view)
        })
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });
}
