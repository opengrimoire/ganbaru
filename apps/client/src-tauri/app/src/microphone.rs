//! Microphone access for app webviews.
//!
//! Quick note voice recordings capture audio in the webview. WebKitGTK ships with media capture
//! disabled and refuses every capture request no handler answers, so on Linux this plugin turns
//! capture on for app webviews and allows audio-only requests while the main frame shows the
//! bundled app document. Camera and screen requests, and requests from any other document, are
//! refused. Chat preview webviews answer their own requests and are exempt. WebView2 on Windows
//! asks the user through its own prompt, so the plugin adds nothing there.

use tauri::Runtime;
use tauri::plugin::{Builder, TauriPlugin};

/// Plugin name registered with the Tauri builder.
pub const PLUGIN_NAME: &str = "app-microphone";

/// Builds the plugin that lets app webviews record audio.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new(PLUGIN_NAME);
    #[cfg(target_os = "linux")]
    let builder = builder.on_webview_ready(webkit::install);
    builder.build()
}

#[cfg(target_os = "linux")]
mod webkit {
    use crate::navigation_guard;
    use tauri::{Runtime, Url, Webview};
    use webkit2gtk::glib::object::Cast;
    use webkit2gtk::{
        PermissionRequest, PermissionRequestExt, SettingsExt, UserMediaPermissionRequest,
        UserMediaPermissionRequestExt, WebViewExt,
    };

    /// Enables media capture on an app webview and answers its capture requests.
    pub(super) fn install<R: Runtime>(webview: Webview<R>) {
        if navigation_guard::is_exempt(webview.label()) {
            return;
        }
        let guarded = webview.clone();
        let installed = webview.with_webview(move |platform| {
            let view = platform.inner();
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_enable_media_stream(true);
            }
            view.connect_permission_request(move |view, request| {
                let Some(capture) = request.downcast_ref::<UserMediaPermissionRequest>() else {
                    return false;
                };
                let document = view.uri().and_then(|uri| Url::parse(&uri).ok());
                let shows_app = document
                    .as_ref()
                    .is_some_and(|url| navigation_guard::shows_app_origin(&guarded, url));
                answer(request, admits(capture, shows_app));
                true
            });
        });
        if let Err(error) = installed {
            eprintln!(
                "[microphone] media capture unavailable in webview {}: {error}",
                webview.label()
            );
        }
    }

    fn admits(capture: &UserMediaPermissionRequest, shows_app: bool) -> bool {
        is_admitted(
            capture.is_for_audio_device(),
            capture.is_for_video_device(),
            shows_app,
        )
    }

    fn answer(request: &PermissionRequest, allow: bool) {
        if allow {
            request.allow();
        } else {
            request.deny();
        }
    }

    /// Whether a capture request may proceed: audio only, from the bundled app document.
    pub(super) fn is_admitted(audio: bool, video: bool, shows_app: bool) -> bool {
        audio && !video && shows_app
    }

    #[cfg(test)]
    mod tests {
        use super::is_admitted;

        #[test]
        fn only_audio_requests_from_the_app_document_are_admitted() {
            assert!(is_admitted(true, false, true));
            assert!(!is_admitted(true, false, false));
            assert!(!is_admitted(true, true, true));
            assert!(!is_admitted(false, true, true));
            assert!(!is_admitted(false, false, true));
        }
    }
}
