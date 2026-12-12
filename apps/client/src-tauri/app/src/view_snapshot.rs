//! Small images of what the Android app shows on screen, which its tab switcher previews tabs with.
//!
//! The image goes only to the page that asked, which keeps it in its own storage for a limited time.

use serde::Deserialize;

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

/// Copies a region of the app window to a JPEG data URL, or returns `None` while the window is kept
/// out of screenshots or the region is off screen.
#[cfg(target_os = "android")]
#[tauri::command]
pub async fn view_snapshot(
    app: tauri::AppHandle,
    region: ViewSnapshotRegion,
) -> Result<Option<String>, String> {
    use ganbaru_mobile_media::{MobileMediaExt, MobileViewRegion};
    app.mobile_media()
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
        .await
}

/// Other platforms have no window copy adapter. Desktop test builds compile this so the mobile root's
/// handler paths stay type-checked.
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn view_snapshot(_region: ViewSnapshotRegion) -> Result<Option<String>, String> {
    Err("window snapshots are not available on this platform".to_string())
}
