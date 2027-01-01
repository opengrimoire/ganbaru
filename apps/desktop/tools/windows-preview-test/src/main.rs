//! Shows a local page in a GPUI window with `gpui-webview`, checks it, writes a JSON file, and ends.
//!
//! Usage: preview-windows-test RESULT.json [HOLD_SECONDS]
extern crate gpui_kit as gpui;

#[cfg(windows)]
mod native;
#[cfg(not(windows))]
#[path = "native_missing.rs"]
mod native;

use gpui_kit::*;
use gpui_webview::WebView;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// The program ends at this time, whatever it waits for.
const TIME_LIMIT: Duration = Duration::from_secs(55);
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
const STEP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HOLD_SECONDS: u64 = 15;
const REQUIRED: [&str; 4] = ["loaded", "script_value", "script_changed_page", "screenshot"];

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Embedded page</title>
<style>body{margin:0;font:16px sans-serif;background:#dbe8ff}button,input{position:absolute;left:20px;width:200px;height:40px}button{top:60px}input{top:120px}p{margin:20px}</style>
<p id="text">A page from a string</p><button id="go">Click me</button><input id="name">
<script>window.trusted=0;document.getElementById('go').onclick=e=>{if(e.isTrusted)window.trusted++}</script>"#;

struct TestWindow {
    page: Entity<WebView>,
}

impl Render for TestWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x222222))
            .child("GPUI content")
            .child(div().absolute().left(px(200.)).top(px(40.)).w(px(560.)).h(px(420.)).child(self.page.clone()))
            .child(div().absolute().left(px(120.)).top(px(260.)).w(px(300.)).h(px(80.)).bg(rgb(0xff9933)).child("GPUI box"))
    }
}

/// Waits for a callback, and gives `None` when it does not come in time.
async fn wait<T>(mut receiver: oneshot::Receiver<T>, limit: Duration, cx: &AsyncWindowContext) -> Option<T> {
    let started = Instant::now();
    loop {
        match receiver.try_recv() {
            Ok(value) => return Some(value),
            Err(oneshot::error::TryRecvError::Closed) => return None,
            Err(oneshot::error::TryRecvError::Empty) if started.elapsed() > limit => return None,
            Err(oneshot::error::TryRecvError::Empty) => {}
        }
        cx.background_executor().timer(Duration::from_millis(50)).await;
    }
}

/// Runs a script in the page and returns its value.
async fn evaluate(page: &Entity<WebView>, script: &str, cx: &mut AsyncWindowContext) -> Option<Value> {
    let (sender, receiver) = oneshot::channel();
    let sender = std::sync::Mutex::new(Some(sender));
    page.read_with(cx, |page, _| {
        page.evaluate_script_with_callback(script, move |value| {
            if let Some(sender) = sender.lock().ok().and_then(|mut sender| sender.take()) {
                let _ = sender.send(value);
            }
        })
    })
    .ok()?;
    serde_json::from_str(&wait(receiver, STEP_TIMEOUT, cx).await?).ok()
}

/// Sends a DevTools command that gives the page input as the user would.
async fn devtools(page: &Entity<WebView>, method: &str, parameters: Value, cx: &mut AsyncWindowContext) -> bool {
    let (sender, receiver) = oneshot::channel();
    page.read_with(cx, |page, _| native::devtools(page, method, &parameters.to_string(), sender));
    matches!(wait(receiver, STEP_TIMEOUT, cx).await, Some(Ok(())))
}

async fn check(
    page: Entity<WebView>,
    loaded: oneshot::Receiver<()>,
    picture: PathBuf,
    cx: &mut AsyncWindowContext,
) -> Map<String, Value> {
    let started = Instant::now();
    let mut results = Map::new();
    let is_loaded = wait(loaded, LOAD_TIMEOUT, cx).await.is_some();
    results.insert("loaded".into(), json!(is_loaded));
    results.insert("load_milliseconds".into(), json!(started.elapsed().as_millis() as u64));
    if !is_loaded {
        return results;
    }
    let value = evaluate(&page, "({sum: 6 * 7, title: document.title, agent: navigator.userAgent})", cx).await;
    results.insert("script_value".into(), json!(value.as_ref().is_some_and(|value| value["sum"] == 42)));
    results.insert("script_returned".into(), json!(value));
    let changed = evaluate(&page, "(()=>{text.textContent='Changed by a script';return text.textContent})()", cx).await;
    results.insert("script_changed_page".into(), json!(changed == Some(json!("Changed by a script"))));

    for kind in ["mousePressed", "mouseReleased"] {
        devtools(&page, "Input.dispatchMouseEvent", json!({"type": kind, "x": 60, "y": 80, "button": "left", "clickCount": 1}), cx).await;
    }
    let clicks = evaluate(&page, "window.trusted", cx).await;
    results.insert("trusted_click".into(), json!(clicks == Some(json!(1))));
    evaluate(&page, "(()=>{document.getElementById('name').focus();return true})()", cx).await;
    devtools(&page, "Input.insertText", json!({"text": "typed"}), cx).await;
    let typed = evaluate(&page, "document.getElementById('name').value", cx).await;
    results.insert("trusted_typing".into(), json!(typed == Some(json!("typed"))));

    let (sender, receiver) = oneshot::channel();
    page.read_with(cx, |page, _| native::capture(page, sender));
    let captured = wait(receiver, STEP_TIMEOUT, cx).await.unwrap_or_else(|| Err("no answer".into()));
    let captured = captured.and_then(|png| {
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("the bytes are not a PNG picture".into());
        }
        std::fs::write(&picture, &png).map_err(|error| error.to_string())?;
        Ok(png.len())
    });
    results.insert("screenshot".into(), json!(captured.is_ok()));
    results.insert("screenshot_result".into(), json!(captured.map_or_else(|error| error, |size| format!("{size} bytes"))));
    results
}

/// Stops the renderer of the page, and checks that the app still runs and can load a page again.
async fn check_crash(page: Entity<WebView>, cx: &mut AsyncWindowContext) -> Map<String, Value> {
    let mut results = Map::new();
    let (sender, receiver) = oneshot::channel();
    page.read_with(cx, |page, _| native::on_process_failed(page, sender));
    // The command has no answer when it works, because the renderer is gone.
    let (ignored, _answer) = oneshot::channel();
    page.read_with(cx, |page, _| native::devtools(page, "Page.crash", "{}", ignored));
    let failure = wait(receiver, STEP_TIMEOUT, cx).await;
    results.insert("renderer_failure_kind".into(), json!(failure));
    let reloaded = page.read_with(cx, |page, _| page.load_html(PAGE)).is_ok();
    cx.background_executor().timer(Duration::from_secs(2)).await;
    let value = evaluate(&page, "document.title", cx).await;
    results.insert(
        "renderer_crash_survived".into(),
        json!(failure.is_some() && reloaded && value == Some(json!("Embedded page"))),
    );
    results
}

fn write_result(path: &Path, mut results: Map<String, Value>) -> bool {
    let passed = REQUIRED.iter().all(|name| results.get(*name) == Some(&json!(true)));
    results.insert("passed".into(), json!(passed));
    results.insert("system".into(), json!(std::env::consts::OS));
    results.insert("webview_version".into(), json!(wry::webview_version().map_err(|error| error.to_string())));
    let text = Value::Object(results).to_string();
    println!("{text}");
    std::fs::write(path, text).is_ok() && passed
}

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let Some(result) = arguments.next().map(PathBuf::from) else {
        eprintln!("usage: preview-windows-test RESULT.json [HOLD_SECONDS]");
        std::process::exit(64);
    };
    let hold = arguments.next().and_then(|text| text.to_str()?.parse().ok()).unwrap_or(5_u64).min(MAX_HOLD_SECONDS);
    let finished = Arc::new(AtomicBool::new(false));
    let (watched, late_result) = (finished.clone(), result.clone());
    std::thread::spawn(move || {
        std::thread::sleep(TIME_LIMIT);
        if !watched.load(Ordering::SeqCst) {
            write_result(&late_result, Map::from_iter([("error".into(), json!("time limit"))]));
        }
        std::process::exit(1);
    });
    gpui_webview_app().run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::new(point(px(40.), px(40.)), size(px(800.), px(500.)));
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let opened = cx.open_window(options, {
            let result = result.clone();
            move |window, cx| {
                let (sender, loaded) = oneshot::channel();
                let sender = std::cell::RefCell::new(Some(sender));
                let data = std::env::temp_dir().join(format!("preview-windows-test-{}", std::process::id()));
                start_toolkit();
                // The context must live as long as the page, which lives until the process ends.
                let context = Box::leak(Box::new(wry::WebContext::new(Some(data))));
                let builder = wry::WebViewBuilder::new_with_web_context(context)
                    .with_html(PAGE)
                    .with_on_page_load_handler(move |event, _| {
                        if matches!(event, wry::PageLoadEvent::Finished) {
                            if let Some(sender) = sender.borrow_mut().take() {
                                let _ = sender.send(());
                            }
                        }
                    });
                let page = match WebView::build(builder, window, cx) {
                    Ok(page) => cx.new(|_| page),
                    Err(error) => {
                        write_result(&result, Map::from_iter([("error".into(), json!(error.to_string()))]));
                        std::process::exit(1);
                    }
                };
                let checked = page.clone();
                window
                    .spawn(cx, async move |cx| {
                        let mut results = check(checked.clone(), loaded, result.with_extension("png"), cx).await;
                        // Keep the healthy page on screen for a picture of the desktop.
                        cx.background_executor().timer(Duration::from_secs(hold)).await;
                        if results.get("loaded") == Some(&json!(true)) {
                            results.extend(check_crash(checked, cx).await);
                        }
                        finished.store(true, Ordering::SeqCst);
                        let passed = write_result(&result, results);
                        std::process::exit(i32::from(!passed));
                    })
                    .detach();
                cx.new(|_| TestWindow { page })
            }
        });
        cx.spawn(async move |_| {
            if let Err(error) = opened.await {
                write_result(&result, Map::from_iter([("error".into(), json!(format!("window: {error:#}")))]));
                std::process::exit(1);
            }
        })
        .detach();
    });
}

/// A web context needs GTK on Linux. Windows needs nothing.
fn start_toolkit() {
    #[cfg(target_os = "linux")]
    {
        gtk::gdk::set_allowed_backends("x11");
        gtk::init().expect("GTK");
    }
}

#[cfg(target_os = "linux")]
fn gpui_webview_app() -> Application {
    gpui_kit::platform::linux(WindowingModes::X11)
}

#[cfg(not(target_os = "linux"))]
fn gpui_webview_app() -> Application {
    gpui_kit::application()
}
