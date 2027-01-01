//! Signals of the system that end the app.

use super::bridge::Bridge;
use super::exit::{ExitCause, ExitOwner};
use gpui_kit::{App, Entity, Task};

/// Ends the app when the system asks for it, for as long as the returned task lives.
#[cfg(unix)]
pub fn follow(bridge: &Bridge, exit: Entity<ExitOwner>, cx: &App) -> Task<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let asked = bridge.read(cx, async {
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut hangup = signal(SignalKind::hangup())?;
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
            _ = hangup.recv() => {}
        }
        Ok::<_, std::io::Error>(())
    });
    cx.spawn(async move |cx| match asked.await {
        Ok(()) => cx.update(|cx| {
            exit.update(cx, |exit, cx| exit.request(ExitCause::System, cx));
        }),
        Err(error) => eprintln!("signals do not end the app cleanly: {error}"),
    })
}

/// Windows closes the window at the end of the session, which the close button already covers.
#[cfg(not(unix))]
pub fn follow(_bridge: &Bridge, _exit: Entity<ExitOwner>, _cx: &App) -> Task<()> {
    Task::ready(())
}
