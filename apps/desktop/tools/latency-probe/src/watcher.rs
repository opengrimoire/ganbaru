//! Receives the damage of one window on its own connection and thread.

use std::error::Error;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};

/// The times at which one window drew.
pub struct Watcher {
    window: u32,
    damage: Receiver<Instant>,
}

impl Watcher {
    /// Starts to watch a window and everything inside it.
    pub fn start(window: u32) -> Result<Self, Box<dyn Error>> {
        let (connection, _) = x11rb::connect(None)?;
        connection.damage_query_version(1, 1)?.reply()?;
        connection
            .damage_create(
                connection.generate_id()?,
                window,
                ReportLevel::RAW_RECTANGLES,
            )?
            .check()?;
        let (sender, damage) = channel();
        std::thread::spawn(move || {
            while let Ok(event) = connection.wait_for_event() {
                if matches!(event, Event::DamageNotify(_)) && sender.send(Instant::now()).is_err() {
                    break;
                }
            }
        });
        Ok(Self { window, damage })
    }

    /// The window that this watcher follows.
    pub fn window(&self) -> u32 {
        self.window
    }

    /// Forgets the damage that arrived before this call.
    pub fn discard(&self) {
        while self.damage.try_recv().is_ok() {}
    }

    /// The next damage, if it arrives before the deadline.
    pub fn next_before(&self, deadline: Instant) -> Option<Instant> {
        self.damage
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    }

    /// Every damage until the deadline.
    pub fn until(&self, deadline: Instant) -> Vec<Instant> {
        std::iter::from_fn(|| self.next_before(deadline)).collect()
    }

    /// The last damage before the window rests, or nothing when it draws nothing before the deadline.
    pub fn last_before_quiet(&self, deadline: Instant, quiet: Duration) -> Option<Instant> {
        let mut last = self.next_before(deadline)?;
        while let Some(next) = self.next_before((last + quiet).min(deadline)) {
            last = next;
        }
        Some(last)
    }
}
