//! Ganbaru desktop app drawn with GPUI.

mod admission;
#[allow(dead_code, reason = "the views of the next steps use the other icons")]
mod appearance;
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
use appearance::metrics;
use backend::Backend;
use ganbaru_theme_tokens::Theme;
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
    let launch = Launch::parse(std::env::args_os().skip(1));
    let chosen = launch.as_ref().ok().and_then(|launch| launch.theme);
    match launch.map_err(Refusal::Failed).and_then(start) {
        Ok((backend, connections)) => {
            let (bridge, host) = (backend.bridge().clone(), backend.host().clone());
            run(chosen, move |window, cx| {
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
            run(chosen, move |_, cx| {
                cx.new(|_| RefusalWindow::new(refusal.to_string()))
            });
            ExitCode::FAILURE
        }
    }
}

fn start(launch: Launch) -> Result<(Backend, Connections), Refusal> {
    let folders = AppFolders::of_this_user().map_err(Refusal::Failed)?;
    let keys = KeyStores::of_the_system(folders.config.clone());
    let (receivers, connections) = services::connect();
    let backend = Backend::start(&folders, &launch.vault, keys, receivers)?;
    Ok((backend, connections))
}

/// Shows one window in the chosen theme and returns when the app ended.
fn run<V: Render>(
    chosen: Option<&'static Theme>,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let application = gpui_kit::application().with_assets(appearance::Assets);
    application.run(move |cx| {
        gpui_kit::init(cx);
        if let Err(error) = appearance::install(chosen, cx) {
            eprintln!("{error}");
        }
        let build = |window: &mut Window, cx: &mut App| {
            window.set_rem_size(px(metrics::REM));
            build(window, cx)
        };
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
