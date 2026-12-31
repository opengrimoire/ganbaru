//! The Music owner of one open vault.
//!
//! [`session::MusicService`] is the handle to one serialized session. It plays through a
//! supplied [`session::backend::PlaybackBackend`], follows committed Focus effects and Calendar
//! soundtracks, and pauses before the host replaces the vault. Around it are the soundscape
//! engine, library work on local files, the device-local grants of music files and root bindings,
//! the loopback host of local media, YouTube and Spotify lookups, and the endpoint of the browser
//! tabs. The host supplies windows, media controls, and
//! platform players, so this crate has no window toolkit.

#[cfg(not(target_os = "ios"))]
pub mod artwork_files;
#[cfg(not(target_os = "ios"))]
pub mod interchange_files;
#[cfg(desktop)]
pub mod library_files;
pub mod library_transfer;
mod library_work;
#[cfg(not(target_os = "ios"))]
pub mod media_folder;
#[cfg(desktop)]
pub mod media_server;
pub mod path_authority;
#[cfg(not(target_os = "ios"))]
pub mod picture_cache;
#[cfg(not(target_os = "ios"))]
pub mod response_body;
#[cfg(not(target_os = "ios"))]
pub mod root_bindings;
#[cfg(not(target_os = "ios"))]
pub mod session;
#[cfg(not(target_os = "ios"))]
pub mod soundscape;
#[cfg(not(target_os = "ios"))]
pub mod soundscape_library;
#[cfg(not(target_os = "ios"))]
pub mod soundscape_paths;
#[cfg(not(target_os = "ios"))]
pub mod spotify;
pub mod surroundings;
pub mod sync;
#[cfg(all(desktop, any(test, feature = "test-support")))]
pub mod test_support;
#[cfg(not(target_os = "ios"))]
pub mod track_files;
#[cfg(target_os = "linux")]
pub mod video_stills;
#[cfg(not(target_os = "ios"))]
pub mod youtube;
#[cfg(desktop)]
pub mod youtube_tab;
