//! Ganbaru desktop app drawn with GPUI.

mod admission;
mod backend;
#[cfg(feature = "driver")]
mod exit_probe;
mod launch;
mod main_window;
mod platform;
mod refusal_window;
#[allow(
    dead_code,
    unused_imports,
    reason = "the views of the next steps use the rest of the bridge"
)]
mod services;
mod shortcuts;
#[cfg(test)]
mod test_support;

use admission::Refusal;
use backend::Backend;
use gpui_kit::*;
use launch::Launch;
use main_window::MainWindow;
use platform::{AppFolders, KeyStores};
use refusal_window::RefusalWindow;
use services::{Connections, ExitCause, Services};
use std::process::ExitCode;

fn main() -> ExitCode {
    ganbaru_chat_services::terminal::capture_launch_environment();
    ganbaru_host::process::install_default_tls_crypto_provider();
    ganbaru_host::process::select_credential_store();
    match start() {
        Ok((backend, connections)) => {
            let (bridge, host) = (backend.bridge().clone(), backend.host().clone());
            run(move |window, cx| {
                #[cfg(feature = "driver")]
                let asker = connections.asker.clone();
                Services::install(bridge, host, connections, cx);
                main_window::bind_keys(cx);
                #[cfg(feature = "driver")]
                exit_probe::start(asker, cx);
                cx.new(|cx| MainWindow::new(window, cx))
            });
            backend.finish();
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("{refusal}");
            run(move |_, cx| cx.new(|_| RefusalWindow::new(refusal.to_string())));
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(Backend, Connections), Refusal> {
    let launch = Launch::parse(std::env::args_os().skip(1)).map_err(Refusal::Failed)?;
    let folders = AppFolders::of_this_user().map_err(Refusal::Failed)?;
    let keys = KeyStores::of_the_system(folders.config.clone());
    let (receivers, connections) = services::connect();
    let backend = Backend::start(&folders, &launch.vault, keys, receivers)?;
    Ok((backend, connections))
}

/// Shows one window and returns when the app ended.
fn run<V: Render>(build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static) {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, build).detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if !cx.windows().is_empty() {
                return;
            }
            // The system can take the window away without a question to the app.
            if cx.has_global::<Services>() {
                Services::request_exit(ExitCause::System, cx);
            } else {
                cx.quit();
            }
        })
        .detach();
    });
}
