//! Loopback endpoint through which a browser tab plays YouTube for Music.
//!
//! The endpoint opens when something needs it and stays open until the app exits. The private
//! endpoint file tells the messaging host of the browser extension where it is. The Music owner
//! holds the player state and decides what the tab does.

mod link;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use link::{Hub, Link, LinkEvent, Presence};

use crate::distractions::state_files::{ExtensionContact, last_extension_contact};
use chrono::{DateTime, TimeDelta, Utc};
use ganbaru_youtube_tab::{
    endpoint::{self, Endpoint},
    protocol::PlaylistId,
};
use link::PlaylistError;
use serde::Serialize;
use std::{
    io,
    net::{Ipv4Addr, TcpListener},
    num::NonZeroU16,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tauri::Manager;
use tokio::{sync::mpsc, task::AbortHandle, time::timeout};

/// The extension looks for the endpoint every 30 seconds.
const CONNECT_LIMIT: Duration = Duration::from_secs(40);
/// The extension gives up after 20 seconds and then says so.
const PLAYLIST_LIMIT: Duration = Duration::from_secs(25);
const CONTACT_INTERVAL: Duration = Duration::from_secs(10);
/// An up to date extension connects at once after it learns about the endpoint.
const CONNECT_GRACE: TimeDelta = TimeDelta::seconds(10);
/// Reports that may wait for the Music owner.
const EVENT_CAPACITY: usize = 8;
const FINISH_LIMIT: Duration = Duration::from_millis(500);
/// Message whose answer tells the extension about the endpoint.
const STATE_POLL: &str = "get_state";

enum EndpointState {
    Closed,
    Open {
        endpoint: Endpoint,
        listener: AbortHandle,
    },
    /// The app exits, so nothing opens the endpoint again.
    Finished,
}

/// Owner of the endpoint and its file.
pub(crate) struct YoutubeTab {
    hub: Arc<Hub>,
    events: mpsc::Sender<LinkEvent>,
    config_dir: PathBuf,
    endpoint: Mutex<EndpointState>,
}

impl YoutubeTab {
    fn new(config_dir: PathBuf) -> (Self, mpsc::Receiver<LinkEvent>) {
        let (events, receiver) = mpsc::channel(EVENT_CAPACITY);
        (
            Self {
                hub: Arc::default(),
                events,
                config_dir,
                endpoint: Mutex::new(EndpointState::Closed),
            },
            receiver,
        )
    }

    /// Opens the endpoint unless it is open. This writes a file, so call it on a blocking thread.
    fn open(
        &self,
        runtime: &tokio::runtime::Handle,
        contact: impl Fn() -> Option<ExtensionContact> + Clone + Send + 'static,
    ) -> io::Result<()> {
        let mut state = self.endpoint.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*state, EndpointState::Closed) {
            return Ok(());
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = NonZeroU16::new(listener.local_addr()?.port())
            .ok_or_else(|| io::Error::other("the loopback listener has no port"))?;
        let listener = {
            let _runtime = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let endpoint = Endpoint::new(port)?;
        endpoint.write(&self.config_dir)?;
        let (token, hub, events) = (
            endpoint.token.clone(),
            Arc::clone(&self.hub),
            self.events.clone(),
        );
        let task = runtime.spawn(async move {
            tokio::join!(
                link::serve(listener, token, Arc::clone(&hub), events),
                watch_contacts(&hub, contact)
            )
        });
        *state = EndpointState::Open {
            endpoint,
            listener: task.abort_handle(),
        };
        Ok(())
    }

    /// Removes the file of a launch that did not exit cleanly.
    fn remove_stale(&self) -> io::Result<()> {
        let state = self.endpoint.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, EndpointState::Closed) {
            endpoint::remove_stale(&self.config_dir)
        } else {
            Ok(())
        }
    }

    /// Closes the endpoint for good and removes its file.
    fn finish(&self) -> io::Result<()> {
        let mut state = self.endpoint.lock().unwrap_or_else(PoisonError::into_inner);
        match std::mem::replace(&mut *state, EndpointState::Finished) {
            EndpointState::Open { endpoint, listener } => {
                listener.abort();
                endpoint.remove(&self.config_dir)
            }
            EndpointState::Closed | EndpointState::Finished => Ok(()),
        }
    }
}

/// Finds an installed extension that learned about the endpoint and still does not connect.
async fn watch_contacts(
    hub: &Hub,
    contact: impl Fn() -> Option<ExtensionContact> + Clone + Send + 'static,
) {
    let mut presence = hub.subscribe();
    loop {
        // Only a contact after this moment tells about the extension that is installed now.
        let since = Utc::now();
        presence.borrow_and_update();
        while matches!(hub.presence(), Presence::Waiting) {
            if timeout(CONTACT_INTERVAL, presence.changed()).await.is_ok() {
                continue;
            }
            let contact = contact.clone();
            let contact = tauri::async_runtime::spawn_blocking(contact).await;
            if let Ok(Some(contact)) = contact
                && proves_outdated(&contact, since, Utc::now())
            {
                hub.mark_outdated();
            }
        }
        while !matches!(hub.presence(), Presence::Waiting) {
            if presence.changed().await.is_err() {
                return;
            }
        }
    }
}

fn proves_outdated(contact: &ExtensionContact, since: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    contact.message_type == STATE_POLL && contact.at >= since && now - contact.at >= CONNECT_GRACE
}

/// Installs the endpoint owner and returns the events for the Music owner.
pub(crate) fn setup(app: &tauri::AppHandle) -> Result<mpsc::Receiver<LinkEvent>, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?;
    let (tab, events) = YoutubeTab::new(config_dir);
    if !app.manage(tab) {
        return Err("the YouTube tab player is already installed".to_string());
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = app.state::<YoutubeTab>().remove_stale() {
            eprintln!("YouTube tab player: remove an old endpoint file: {error}");
        }
    });
    Ok(events)
}

/// Returns the connection state, or `None` before [`setup`].
pub(crate) fn hub(app: &tauri::AppHandle) -> Option<Arc<Hub>> {
    app.try_state::<YoutubeTab>()
        .map(|tab| Arc::clone(&tab.hub))
}

/// Opens the endpoint so that a browser can connect. An open endpoint stays as it is.
pub(crate) async fn open(app: &tauri::AppHandle) -> Result<(), String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tab = app
            .try_state::<YoutubeTab>()
            .ok_or_else(|| "the YouTube tab player is not installed".to_string())?;
        let contacts = app.clone();
        tab.open(tauri::async_runtime::handle().inner(), move || {
            last_extension_contact(&contacts)
        })
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Opens the endpoint for work that goes on without it when that fails.
pub(crate) async fn open_or_log(app: &tauri::AppHandle) {
    if let Err(error) = open(app).await {
        eprintln!("YouTube tab player: open the endpoint: {error}");
    }
}

/// Closes the managed tab and the endpoint before the app exits, within a short time.
pub(crate) async fn finish(app: &tauri::AppHandle) {
    let Some(hub) = hub(app) else {
        return;
    };
    let mut presence = hub.subscribe();
    if matches!(hub.presence(), Presence::Linked(_)) {
        let closed = async {
            super::session::runtime::release_youtube_tab(app).await;
            // The connection frees playback only after its last command went out.
            while matches!(hub.presence(), Presence::Linked(_)) {
                if presence.changed().await.is_err() {
                    break;
                }
            }
        };
        if timeout(FINISH_LIMIT, closed).await.is_err() {
            eprintln!("YouTube tab player: the browser did not take the last command in time");
        }
    }
    if let Err(error) = app.state::<YoutubeTab>().finish() {
        eprintln!("YouTube tab player: remove the endpoint file: {error}");
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct YoutubeTabPlaylist {
    title: Option<String>,
    total: Option<u64>,
    videos: Vec<YoutubeTabPlaylistVideo>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct YoutubeTabPlaylistVideo {
    video_id: String,
    title: Option<String>,
    channel: Option<String>,
    duration_ms: Option<u64>,
}

impl From<link::PlaylistRead> for YoutubeTabPlaylist {
    fn from(read: link::PlaylistRead) -> Self {
        Self {
            title: read.title,
            total: read.total,
            videos: read
                .videos
                .into_iter()
                .map(|video| YoutubeTabPlaylistVideo {
                    video_id: video.video_id.into(),
                    title: video.title.map(String::from),
                    channel: video.channel.map(String::from),
                    duration_ms: video.duration_ms,
                })
                .collect(),
        }
    }
}

/// Reads the videos of a playlist page through the browser extension.
///
/// # Errors
///
/// Returns one of the codes of [`PlaylistError::code`].
#[tauri::command]
pub(crate) async fn music_youtube_tab_read_playlist(
    app: tauri::AppHandle,
    playlist_id: String,
) -> Result<YoutubeTabPlaylist, &'static str> {
    let playlist_id =
        PlaylistId::try_from(playlist_id).map_err(|_| PlaylistError::NotFound.code())?;
    if let Err(error) = open(&app).await {
        eprintln!("YouTube tab player: open the endpoint: {error}");
        return Err(PlaylistError::Unavailable.code());
    }
    let hub = hub(&app).ok_or(PlaylistError::Unavailable.code())?;
    hub.read_playlist(playlist_id, CONNECT_LIMIT, PLAYLIST_LIMIT)
        .await
        .map(YoutubeTabPlaylist::from)
        .map_err(PlaylistError::code)
}

/// Brings the managed tab to the front, for a click that only the user can make.
#[tauri::command]
pub(crate) async fn music_youtube_tab_show(
    app: tauri::AppHandle,
) -> ganbaru_music_library::MusicLibraryResult<()> {
    super::session::runtime::show_youtube_tab(&app).await
}
