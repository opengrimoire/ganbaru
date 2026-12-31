//! The small window that shows a dictation in another app. It never takes the focus, which belongs
//! to the text under the caret.

use crate::dictation::anywhere::session::{Listening, Status};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tauri::utils::config::Color;
use tauri::{AppHandle, Emitter, PhysicalPosition, PhysicalSize, WebviewUrl};
use tauri::{WebviewWindow, WebviewWindowBuilder};

/// The capability `dictation-status` names this prefix.
const LABEL_PREFIX: &str = "dictation-status-";
const PAGE: &str = "index.html?ganbaruWindow=dictationStatus";
const STATUS_EVENT: &str = "dictation-status";
const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 76.0;
/// Space between the window and the taskbar.
const MARGIN: f64 = 24.0;
/// `--popover` of the dark theme in `app.css`, which the page has too.
const BACKGROUND: Color = Color(0x35, 0x36, 0x38, 0xff);
/// How often an unchanged status is repeated, for a page that has just loaded.
const REPEAT: Duration = Duration::from_millis(250);

static NEXT: AtomicU64 = AtomicU64::new(1);

/// What the page of the window shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    listening: Listening,
    text: String,
    pending: String,
    level: f32,
}

pub struct StatusWindow {
    app: AppHandle,
    label: String,
    shown: Option<(Instant, Message)>,
    /// The thread of the window destroys it when this is gone.
    _open: Sender<()>,
}

impl StatusWindow {
    /// Opens the window without a wait. Returns `None` when it cannot, and the dictation goes on.
    pub fn open(app: &AppHandle, title: &str) -> Option<Self> {
        // A window that closes keeps its label for a moment.
        let label = format!("{LABEL_PREFIX}{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let (open, closed) = mpsc::channel();
        let thread = {
            let (app, label, title) = (app.clone(), label.clone(), title.to_owned());
            std::thread::Builder::new()
                .name("dictation-status".into())
                .spawn(move || keep(&app, &label, &title, &closed))
        };
        if let Err(error) = thread {
            eprintln!("[dictation] starting the status window: {error}");
            return None;
        }
        Some(Self {
            app: app.clone(),
            label,
            shown: None,
            _open: open,
        })
    }

    pub fn show(&mut self, status: &Status, text: &str) {
        let message = Message {
            listening: status.listening,
            text: text.to_owned(),
            pending: status.pending.clone(),
            level: status.level,
        };
        let now = Instant::now();
        if self
            .shown
            .as_ref()
            .is_some_and(|(at, shown)| *shown == message && now - *at < REPEAT)
        {
            return;
        }
        if let Err(error) = self.app.emit_to(&self.label, STATUS_EVENT, &message) {
            eprintln!("[dictation] showing the status: {error}");
        }
        self.shown = Some((now, message));
    }
}

/// Shows the window until `closed` disconnects.
fn keep(app: &AppHandle, label: &str, title: &str, closed: &Receiver<()>) {
    match build(app, label, title) {
        Ok(window) => {
            // Nothing is ever sent, so this returns when the dictation ends.
            let _ = closed.recv();
            if let Err(error) = window.destroy() {
                eprintln!("[dictation] closing the status window: {error}");
            }
        }
        Err(error) => eprintln!("[dictation] opening the status window: {error}"),
    }
}

/// Only the first appearance of a window respects `focused(false)`, and a later change of its
/// style shows it again with the focus. So the builder sets everything, and only the place, the
/// size, and the input are set afterwards.
fn build(app: &AppHandle, label: &str, title: &str) -> tauri::Result<WebviewWindow> {
    let place = place(app)?;
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(PAGE.into()))
        .title(title)
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .closable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(true)
        .background_color(BACKGROUND)
        .focused(false)
        .focusable(false)
        .visible(true);
    if let Some(place) = &place {
        let position = place.position.to_logical::<f64>(place.scale);
        builder = builder.position(position.x, position.y);
    }
    let window = builder.build()?;
    // Clicks must not take the focus from the text.
    window.set_enabled(false)?;
    if let Some(place) = place {
        // A screen with another scale than the main one needs its own pixels.
        window.set_position(place.position)?;
        window.set_size(place.size)?;
    }
    Ok(window)
}

struct Place {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    scale: f64,
}

/// The bottom center of the screen where the user works.
fn place(app: &AppHandle) -> tauri::Result<Option<Place>> {
    let cursor = app.cursor_position()?;
    let monitor = match app.monitor_from_point(cursor.x, cursor.y)? {
        Some(monitor) => Some(monitor),
        None => app.primary_monitor()?,
    };
    Ok(monitor.map(|monitor| {
        let scale = monitor.scale_factor();
        let size = tauri::LogicalSize::new(WIDTH, HEIGHT).to_physical::<u32>(scale);
        let margin = tauri::LogicalSize::new(0.0, MARGIN).to_physical::<u32>(scale);
        let area = monitor.work_area();
        let left = area.size.width.saturating_sub(size.width) / 2;
        let top = area.size.height.saturating_sub(size.height + margin.height);
        Place {
            position: PhysicalPosition::new(
                area.position.x.saturating_add_unsigned(left),
                area.position.y.saturating_add_unsigned(top),
            ),
            size,
            scale,
        }
    }))
}
