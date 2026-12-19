//! Small images of what the Android app shows on screen, which its tab switcher previews tabs with.
//!
//! The image goes only to the page that asked, which keeps it in its own storage for a limited time.

#[cfg(any(target_os = "android", test))]
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use tauri::ipc::Response;

/// Width of a preview in pixels, about one tab card on a dense phone screen.
#[cfg(target_os = "android")]
const PREVIEW_IMAGE_WIDTH: u32 = 400;

/// A part of the page in page units, with the page width that maps those units to window pixels.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct ViewSnapshotRegion {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    page_width: f64,
}

/// Start of the data URLs the Android plugin returns, whose bridge carries only JSON.
#[cfg(any(target_os = "android", test))]
const SNAPSHOT_PREFIX: &str = "data:image/jpeg;base64,";

/// The answer the page gets: the JPEG bytes, or no bytes when there is no image.
///
/// # Errors
///
/// Returns a message when the plugin returned something other than a JPEG data URL.
#[cfg(any(target_os = "android", test))]
fn snapshot_bytes(data_url: Option<&str>) -> Result<Vec<u8>, String> {
    let Some(data_url) = data_url else {
        return Ok(Vec::new());
    };
    let encoded = data_url
        .strip_prefix(SNAPSHOT_PREFIX)
        .ok_or_else(|| "the window snapshot is not a JPEG image".to_string())?;
    STANDARD
        .decode(encoded)
        .map_err(|error| format!("the window snapshot could not be decoded: {error}"))
}

/// Copies a region of the app window to a JPEG and returns its bytes, or no bytes while the window is
/// kept out of screenshots or the region is off screen.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn view_snapshot(
    app: tauri::AppHandle,
    region: ViewSnapshotRegion,
) -> Result<Response, String> {
    use ganbaru_mobile_media::{MobileMediaExt, MobileViewRegion};
    let data_url = app
        .mobile_media()
        .view_snapshot(
            MobileViewRegion {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
                page_width: region.page_width,
            },
            PREVIEW_IMAGE_WIDTH,
        )
        .await?;
    snapshot_bytes(data_url.as_deref()).map(Response::new)
}

/// Other platforms have no window copy adapter. Desktop test builds compile this so the mobile root's
/// handler paths stay type-checked.
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn view_snapshot(_region: ViewSnapshotRegion) -> Result<Response, String> {
    Err("window snapshots are not available on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::snapshot_bytes;

    #[test]
    fn the_page_gets_the_image_as_bytes() {
        assert_eq!(
            snapshot_bytes(Some("data:image/jpeg;base64,/9j/4A==")),
            Ok(vec![0xff, 0xd8, 0xff, 0xe0])
        );
    }

    #[test]
    fn a_refused_copy_has_no_bytes() {
        assert_eq!(snapshot_bytes(None), Ok(Vec::new()));
    }

    #[test]
    fn anything_but_a_jpeg_data_url_is_an_error() {
        for value in ["data:image/png;base64,AAAA", "data:image/jpeg;base64,%%%"] {
            assert!(snapshot_bytes(Some(value)).is_err(), "{value}");
        }
    }
}
