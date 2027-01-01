//! WebView2 calls that wry does not offer.
use tokio::sync::oneshot::Sender;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_PROCESS_FAILED_KIND,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler, ProcessFailedEventHandler,
};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::core::HSTRING;
use wry::WebViewExtWindows;

/// Takes a picture of the visible part of the page as PNG bytes.
pub fn capture(view: &wry::WebView, sender: Sender<Result<Vec<u8>, String>>) {
    // SAFETY: A null handle asks for new memory, and `true` gives its release to the stream.
    let stream = match unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) } {
        Ok(stream) => stream,
        Err(error) => {
            let _ = sender.send(Err(error.to_string()));
            return;
        }
    };
    let written = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let _ = sender.send(result.and_then(|()| read(&written)).map_err(|error| error.to_string()));
        Ok(())
    }));
    // SAFETY: The view, the stream, and the handler are live COM objects of this thread. WebView2 keeps its
    // own references for the operation. After an error, the handler is dropped and the receiver sees it.
    let _ = unsafe { view.webview().CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler) };
}

fn read(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut information = STATSTG::default();
    // SAFETY: The structure is writable and has the expected type. The flag avoids a name that needs release.
    unsafe { stream.Stat(&mut information, STATFLAG_NONAME) }?;
    // SAFETY: The stream is live and no output pointer is given.
    unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }?;
    let mut bytes = vec![0_u8; usize::try_from(information.cbSize).unwrap_or(0)];
    let mut offset = 0;
    while offset < bytes.len() {
        let rest = &mut bytes[offset..];
        let mut count = 0;
        // SAFETY: `rest` is writable for the given length, and `count` is writable.
        unsafe { stream.Read(rest.as_mut_ptr().cast(), u32::try_from(rest.len()).unwrap_or(u32::MAX), Some(&mut count)) }
            .ok()?;
        if count == 0 {
            bytes.truncate(offset);
            break;
        }
        offset += count as usize;
    }
    Ok(bytes)
}

/// Sends one command of the DevTools protocol.
pub fn devtools(view: &wry::WebView, method: &str, parameters: &str, sender: Sender<Result<(), String>>) {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
        let _ = sender.send(result.map_err(|error| error.to_string()));
        Ok(())
    }));
    // SAFETY: The strings live for the call, and WebView2 keeps its own reference to the handler.
    let _ = unsafe {
        view.webview().CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(parameters), &handler)
    };
}

/// Reports the first failure of a WebView2 process.
pub fn on_process_failed(view: &wry::WebView, sender: Sender<i32>) {
    let mut sender = Some(sender);
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, arguments| {
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        if let Some(arguments) = arguments {
            // SAFETY: `kind` is writable and has the expected type.
            unsafe { arguments.ProcessFailedKind(&mut kind) }?;
        }
        if let Some(sender) = sender.take() {
            let _ = sender.send(kind.0);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The view is live, and `token` is writable. The handler stays until the page is closed.
    let _ = unsafe { view.webview().add_ProcessFailed(&handler, &mut token) };
}
