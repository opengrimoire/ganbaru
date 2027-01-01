//! Stands in for the WebView2 calls, so that the rest of the test also builds and runs on Linux.
use tokio::sync::oneshot::Sender;

pub fn capture(_: &wry::WebView, sender: Sender<Result<Vec<u8>, String>>) {
    let _ = sender.send(Err("only on Windows".into()));
}

pub fn devtools(_: &wry::WebView, _: &str, _: &str, sender: Sender<Result<(), String>>) {
    let _ = sender.send(Err("only on Windows".into()));
}

pub fn on_process_failed(_: &wry::WebView, _: Sender<i32>) {}
