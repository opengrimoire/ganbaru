//! Desktop native notifications for Calendar, Notes, Projects tasks, Chat, the notifications list, benchmarks, Focus, and the distraction blocker.

#[cfg(target_os = "linux")]
use notify_rust::Hint;
use notify_rust::Notification;
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use crate::sound_effects::{AppSound, AppSoundState};

#[derive(Clone, Serialize)]
struct NotesNotificationOpenPayload {
    page_id: String,
    block_id: Option<String>,
}

#[derive(Clone, Serialize)]
struct ProjectTaskNotificationOpenPayload {
    project_id: String,
    task_id: String,
}

fn apply_linux_notification_hints(
    notification: &mut Notification,
    category: Option<&str>,
    desktop_entry: bool,
    transient: bool,
) {
    #[cfg(target_os = "linux")]
    {
        if let Some(category) = category {
            notification.hint(Hint::Category(category.to_string()));
        }
        if desktop_entry {
            notification.hint(Hint::DesktopEntry("ganbaru".to_string()));
        }
        if transient {
            notification.hint(Hint::Transient(true));
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = notification;
        let _ = category;
        let _ = desktop_entry;
        let _ = transient;
    }
}

/// Notifications that may listen for an action at once; further ones show without action buttons.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const MAX_NOTIFICATION_ACTION_WAITS: usize = 16;
/// How long a shown notification keeps listening for its action.
#[cfg(any(target_os = "linux", test))]
const NOTIFICATION_ACTION_WAIT: std::time::Duration = std::time::Duration::from_secs(120);
const MAX_NOTIFICATION_SUMMARY_CHARS: usize = 160;
const MAX_NOTIFICATION_BODY_CHARS: usize = 1_000;
const NOTIFICATION_TRUNCATION_MARK: char = '\u{2026}';

#[cfg(any(target_os = "linux", target_os = "windows"))]
static NOTIFICATION_ACTION_WAITS: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| {
        std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_NOTIFICATION_ACTION_WAITS))
    });

/// Takes one action wait slot, or strips the action buttons when every slot is taken so the
/// notification never offers an action nothing listens for.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn reserve_action_wait(
    slots: &std::sync::Arc<tokio::sync::Semaphore>,
    notification: &mut Notification,
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    let slot = slots.clone().try_acquire_owned().ok();
    if slot.is_none() {
        notification.actions.clear();
    }
    slot
}

/// Listens for an action until `wait` finishes or `NOTIFICATION_ACTION_WAIT` elapses, then frees
/// the action wait slot.
#[cfg(any(target_os = "linux", test))]
async fn listen_for_action(
    slot: tokio::sync::OwnedSemaphorePermit,
    wait: impl std::future::Future<Output = ()>,
) {
    // An elapsed wait only stops listening; the notification server still owns the notification.
    let _elapsed = tokio::time::timeout(NOTIFICATION_ACTION_WAIT, wait).await;
    drop(slot);
}

/// One notification shown in place of the previous one from the same source while that is still
/// on screen, as Linux notification servers allow, so a burst of Chat messages stays one
/// notification. Only the latest shown notification acts on its buttons.
#[cfg(any(target_os = "linux", test))]
struct ReplacingNotification {
    state: std::sync::Mutex<ReplacingState>,
}

#[cfg(any(target_os = "linux", test))]
struct ReplacingState {
    /// The server id of the latest shown notification.
    shown_id: Option<u32>,
    /// Counts notifications begun, so a late show or action of an older one is ignored.
    turn: u64,
}

#[cfg(any(target_os = "linux", test))]
impl ReplacingNotification {
    const fn new() -> Self {
        Self {
            state: std::sync::Mutex::new(ReplacingState {
                shown_id: None,
                turn: 0,
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ReplacingState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Begins the next notification: returns its turn and the server id it replaces, if any.
    fn begin(&self) -> (u64, Option<u32>) {
        let mut state = self.state();
        state.turn += 1;
        (state.turn, state.shown_id)
    }

    /// Records the server id of the notification of `turn`, unless a newer one has begun.
    fn shown(&self, turn: u64, id: u32) {
        let mut state = self.state();
        if state.turn == turn {
            state.shown_id = Some(id);
        }
    }

    /// Whether the notification of `turn` is still the latest, so its actions apply.
    fn is_current(&self, turn: u64) -> bool {
        self.state().turn == turn
    }
}

/// The notification of messages that mention or write to the reader.
#[cfg(target_os = "linux")]
static CHAT_MESSAGE_NOTIFICATION: ReplacingNotification = ReplacingNotification::new();

/// The notification of a newer app version, so only the newest one is on screen.
#[cfg(target_os = "linux")]
static APP_UPDATE_NOTIFICATION: ReplacingNotification = ReplacingNotification::new();

/// Shows a notification off the calling thread and runs `on_action` for the action the user picks.
///
/// Each listening notification holds one of `MAX_NOTIFICATION_ACTION_WAITS` slots, so repeated
/// requests cannot pin threads or connections; once the slots are taken, notifications still show
/// but without action buttons. On Linux a slot is held for at most `NOTIFICATION_ACTION_WAIT`; a
/// Windows toast holds its slot until it is activated or leaves the screen.
fn spawn_notification<F>(notification: Notification, error_context: &'static str, on_action: F)
where
    F: FnOnce(&str) + Send + 'static,
{
    #[cfg(target_os = "linux")]
    spawn_linux_notification(notification, None, error_context, on_action);

    #[cfg(target_os = "windows")]
    tauri::async_runtime::spawn_blocking(move || {
        let mut notification = notification;
        let action_slot = reserve_action_wait(&NOTIFICATION_ACTION_WAITS, &mut notification);
        let handle = match notification.show() {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("{error_context}: {error}");
                return;
            }
        };
        let Some(_action_slot) = action_slot else {
            return;
        };
        let waited = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
            if let Some(action) = response_action(response) {
                on_action(action);
            }
        });
        if let Err(error) = waited {
            eprintln!("{error_context}: {error}");
        }
    });

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = on_action;
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(error) = notification.show() {
                eprintln!("{error_context}: {error}");
            }
        });
    }
}

/// Shows a notification on Linux as [`spawn_notification`] does; with `replacing`, it takes the
/// place of the latest one shown through it, and acts only while it is that latest one.
#[cfg(target_os = "linux")]
fn spawn_linux_notification<F>(
    notification: Notification,
    replacing: Option<&'static ReplacingNotification>,
    error_context: &'static str,
    on_action: F,
) where
    F: FnOnce(&str) + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let mut notification = notification;
        let turn = replacing.map(|replacing| {
            let (turn, replaced_id) = replacing.begin();
            if let Some(id) = replaced_id {
                notification.id(id);
            }
            turn
        });
        let action_slot = reserve_action_wait(&NOTIFICATION_ACTION_WAITS, &mut notification);
        let handle = match notification.show_async().await {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("{error_context}: {error}");
                return;
            }
        };
        if let (Some(replacing), Some(turn)) = (replacing, turn) {
            replacing.shown(turn, handle.id());
        }
        let Some(action_slot) = action_slot else {
            return;
        };
        let wait = handle.wait_for_action_async(|response| {
            let current = match (replacing, turn) {
                (Some(replacing), Some(turn)) => replacing.is_current(turn),
                _ => true,
            };
            if let Some(action) = response_action(response).filter(|_| current) {
                on_action(action);
            }
        });
        listen_for_action(action_slot, wait).await;
    });
}

/// Returns the action key a notification response invoked, reporting a body click as the D-Bus
/// `"default"` key, or `None` when the notification closed or received a reply.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn response_action(response: &notify_rust::NotificationResponse) -> Option<&str> {
    match response {
        notify_rust::NotificationResponse::Default => Some("default"),
        notify_rust::NotificationResponse::Action(action) => Some(action),
        notify_rust::NotificationResponse::Reply(_)
        | notify_rust::NotificationResponse::Closed(_) => None,
    }
}

fn focus_main_window(app: tauri::AppHandle) {
    let app_for_lookup = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_lookup.get_webview_window("main") {
            if let Err(e) = window.show() {
                eprintln!("Failed to show main window from notification: {e}");
            }
            if let Err(e) = window.unminimize() {
                eprintln!("Failed to unminimize main window from notification: {e}");
            }
            if let Err(e) = window.set_always_on_top(true) {
                eprintln!("Failed to raise main window from notification: {e}");
            }
            crate::app_windows::announce_window_raised(&app_for_lookup, window.label());
            let reset_app = app_for_lookup.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let app_for_reset = reset_app.clone();
                let _ = reset_app.run_on_main_thread(move || {
                    if let Some(window) = app_for_reset.get_webview_window("main") {
                        if let Err(e) = window.set_always_on_top(false) {
                            eprintln!("Failed to restore main window stacking mode: {e}");
                        }
                    }
                });
            });
            if let Err(e) = window.set_focus() {
                eprintln!("Failed to focus main window from notification: {e}");
            }
        }
    });
}

/// Whether the notification server may render body markup: the freedesktop servers notify-rust
/// talks to on Linux and the BSDs. Windows shows text as given.
const BODY_MARKUP: bool = cfg!(all(unix, not(target_os = "macos")));

fn escape_notification_markup(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Shortens `value` to at most `max_chars` characters, marking any cut with an ellipsis.
fn bounded_notification_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    let mut bounded = value
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    bounded.push(NOTIFICATION_TRUNCATION_MARK);
    bounded
}

/// First line of `value`, bounded, or `fallback` when it is blank. Summaries are plain text in
/// the notification specification, so they are not escaped.
fn notification_summary(value: &str, fallback: &str) -> String {
    let summary = value.lines().next().unwrap_or("").trim();
    if summary.is_empty() {
        fallback.to_string()
    } else {
        bounded_notification_text(summary, MAX_NOTIFICATION_SUMMARY_CHARS)
    }
}

/// `value` bounded before it is escaped, so no entity is split, and escaped where the server
/// may render body markup, so text never becomes a link, image, or style.
fn notification_body(value: &str) -> String {
    let bounded = bounded_notification_text(value, MAX_NOTIFICATION_BODY_CHARS);
    if BODY_MARKUP {
        escape_notification_markup(&bounded)
    } else {
        bounded
    }
}

/// Sets the summary and optional body of `notification`. Every notification sets its text here
/// and nowhere else.
fn set_notification_text(
    notification: &mut Notification,
    summary: &str,
    fallback: &str,
    body: Option<&str>,
) {
    notification.summary(&notification_summary(summary, fallback));
    if let Some(body) = body {
        notification.body(&notification_body(body));
    }
}

fn notification_with_text(summary: &str, fallback: &str, body: Option<&str>) -> Notification {
    let mut notification = Notification::new();
    set_notification_text(&mut notification, summary, fallback, body);
    notification
}

#[tauri::command]
pub fn show_event_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    open_calendar: Option<bool>,
    play_sound: Option<bool>,
    app_sounds: State<'_, AppSoundState>,
) {
    if play_sound.unwrap_or(true) {
        app_sounds.play(AppSound::EventNotification);
    }
    let opens_calendar = open_calendar.unwrap_or(false);
    let action_label = if opens_calendar {
        "Open calendar"
    } else {
        "Open Ganbaru"
    };
    let mut notification = notification_with_text(&title, "Calendar event", Some(&body));
    notification
        .appname("Ganbaru")
        .action("open", action_label)
        .timeout(15_000);
    apply_linux_notification_hints(&mut notification, Some("calendar"), true, true);
    spawn_notification(
        notification,
        "Failed to show event notification",
        move |action| {
            if action == "open" || action == "default" {
                if opens_calendar {
                    let _ = app.emit("calendar-notification-open", ());
                }
                focus_main_window(app);
            }
        },
    );
}

#[tauri::command]
pub fn show_notes_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    page_id: String,
    block_id: Option<String>,
    play_sound: Option<bool>,
    app_sounds: State<'_, AppSoundState>,
) {
    if play_sound.unwrap_or(true) {
        app_sounds.play(AppSound::EventNotification);
    }
    let mut notification = notification_with_text(&title, "Note reminder", Some(&body));
    notification
        .appname("Ganbaru")
        .action("open", "Open note")
        .timeout(15_000);
    apply_linux_notification_hints(&mut notification, Some("reminder"), true, true);
    spawn_notification(
        notification,
        "Failed to show notes notification",
        move |action| {
            if action == "open" || action == "default" {
                let _ = app.emit(
                    "notes-notification-open",
                    NotesNotificationOpenPayload { page_id, block_id },
                );
                focus_main_window(app);
            }
        },
    );
}

/// Longest identifier a Chat notification target may carry back to the frontend.
const MAX_CHAT_NOTIFICATION_ID_BYTES: usize = 256;
/// Longest action label a Chat notification shows.
const MAX_CHAT_NOTIFICATION_ACTION_CHARS: usize = 64;

/// Where a Chat notification leads when it is opened: the reply thread of one assignment, the
/// review queue when the notification summarizes several, or a message that mentions or writes to
/// the reader.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatNotificationTarget {
    #[serde(rename_all = "camelCase")]
    Assignment {
        project_id: String,
        channel_id: String,
        reply_thread_id: String,
        assignment_id: String,
    },
    /// The notifications list, for a summary of several agent events.
    Notifications,
    /// A message in a channel or its reply thread, or in a direct conversation when
    /// `channel_id` is `None`. `title` names a direct conversation until its pane reads it.
    #[serde(rename_all = "camelCase")]
    Message {
        project_id: String,
        conversation_id: String,
        channel_id: Option<String>,
        reply_thread_id: Option<String>,
        item_id: String,
        title: Option<String>,
    },
}

impl ChatNotificationTarget {
    /// Whether every identifier is present and bounded, so the open event carries only ids the
    /// frontend could have sent.
    fn is_valid(&self) -> bool {
        match self {
            Self::Assignment {
                project_id,
                channel_id,
                reply_thread_id,
                assignment_id,
            } => [project_id, channel_id, reply_thread_id, assignment_id]
                .iter()
                .all(|id| !id.is_empty() && id.len() <= MAX_CHAT_NOTIFICATION_ID_BYTES),
            Self::Notifications => true,
            Self::Message {
                project_id,
                conversation_id,
                channel_id,
                reply_thread_id,
                item_id,
                title,
            } => {
                let bounded =
                    |id: &String| !id.is_empty() && id.len() <= MAX_CHAT_NOTIFICATION_ID_BYTES;
                [project_id, conversation_id, item_id].into_iter().all(bounded)
                    && channel_id.iter().chain(reply_thread_id).all(bounded)
                    // A reply thread lives in a channel.
                    && (reply_thread_id.is_none() || channel_id.is_some())
                    && title
                        .as_ref()
                        .is_none_or(|title| title.len() <= MAX_CHAT_NOTIFICATION_ID_BYTES)
            }
        }
    }
}

/// Shows a Chat attention notification. Labels come from the frontend catalog; opening it emits
/// `chat-notification-open` with the target and raises the main window. On Linux a message
/// notification replaces the previous one, so the frontend sends every still unread message it covers.
#[tauri::command]
pub fn show_chat_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    open_label: String,
    target: ChatNotificationTarget,
    play_sound: bool,
    app_sounds: State<'_, AppSoundState>,
) -> Result<(), String> {
    if !target.is_valid() {
        return Err("Chat notification target has an empty or oversized identifier".to_owned());
    }
    if play_sound {
        app_sounds.play(AppSound::EventNotification);
    }
    let open_label =
        bounded_notification_text(open_label.trim(), MAX_CHAT_NOTIFICATION_ACTION_CHARS);
    let mut notification = notification_with_text(&title, "Chat", Some(&body));
    notification.appname("Ganbaru").timeout(15_000);
    if !open_label.is_empty() {
        notification.action("open", &open_label);
    }
    apply_linux_notification_hints(&mut notification, Some("im"), true, true);
    let is_message = matches!(target, ChatNotificationTarget::Message { .. });
    let on_action = move |action: &str| {
        if action == "open" || action == "default" {
            let _ = app.emit("chat-notification-open", target);
            focus_main_window(app);
        }
    };
    let error_context = "Failed to show Chat notification";
    // Message notifications replace one another where the system allows it.
    #[cfg(target_os = "linux")]
    if is_message {
        spawn_linux_notification(
            notification,
            Some(&CHAT_MESSAGE_NOTIFICATION),
            error_context,
            on_action,
        );
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = is_message;
    spawn_notification(notification, error_context, on_action);
    Ok(())
}

/// Payload of `collaboration-notification-open`: the received invitation to show.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CollaborationNotificationOpenPayload {
    invitation_id: String,
}

/// Whether `id` is a received invitation id: 32 lowercase hex digits.
fn is_invitation_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Shows a notice of one received invitation, claimed with
/// `collaboration_claim_invitation_notices`. Labels come from the frontend catalog; opening it
/// emits `collaboration-notification-open` with the invitation id and raises the main window.
#[tauri::command]
pub fn show_collaboration_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    open_label: String,
    invitation_id: String,
    play_sound: bool,
    app_sounds: State<'_, AppSoundState>,
) -> Result<(), String> {
    if !is_invitation_id(&invitation_id) {
        return Err("Collaboration notification names no invitation id".to_owned());
    }
    if play_sound {
        app_sounds.play(AppSound::EventNotification);
    }
    let open_label =
        bounded_notification_text(open_label.trim(), MAX_CHAT_NOTIFICATION_ACTION_CHARS);
    let mut notification = notification_with_text(&title, "Invitation", Some(&body));
    notification.appname("Ganbaru").timeout(15_000);
    if !open_label.is_empty() {
        notification.action("open", &open_label);
    }
    apply_linux_notification_hints(&mut notification, Some("im.received"), true, true);
    spawn_notification(
        notification,
        "Failed to show collaboration notification",
        move |action| {
            if action == "open" || action == "default" {
                let _ = app.emit(
                    "collaboration-notification-open",
                    CollaborationNotificationOpenPayload { invitation_id },
                );
                focus_main_window(app);
            }
        },
    );
    Ok(())
}

/// Where a notification of the notifications list leads, as `show_list_notification` takes it
/// and `list-notification-open` returns it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ListNotificationTarget {
    /// The notifications list, for a summary of several rows.
    List,
    /// The invitations inbox, at one invitation when it names one.
    #[serde(rename_all = "camelCase")]
    Invitations { invitation_id: Option<String> },
    /// The contacts list.
    Contacts,
    /// The install of the app update found by the last check.
    AppUpdate,
    /// A section of Settings.
    Settings {
        section: ListNotificationSettingsSection,
    },
}

/// The Settings sections a list notification may open.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ListNotificationSettingsSection {
    Data,
    About,
    Agents,
}

impl ListNotificationTarget {
    /// Whether a named invitation is an invitation id, so the open event carries only ids the
    /// frontend could have sent.
    fn is_valid(&self) -> bool {
        match self {
            Self::Invitations {
                invitation_id: Some(id),
            } => is_invitation_id(id),
            _ => true,
        }
    }
}

/// The longest notifications list row key a list notification carries back.
const MAX_LIST_ROW_KEY_BYTES: usize = 512;

/// Whether a row key is short printable text, so the open event carries back only keys the
/// frontend could have sent.
fn is_list_row_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_LIST_ROW_KEY_BYTES && !key.chars().any(char::is_control)
}

/// What `list-notification-open` carries: where to go, and the row the notification showed,
/// which opening it marks as read. A summary of several rows names none.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListNotificationOpen {
    target: ListNotificationTarget,
    row_key: Option<String>,
}

/// Raises the main window and opens its notifications list, as a summary notification does.
pub(crate) fn open_notifications_list(app: &tauri::AppHandle) {
    let opened = ListNotificationOpen {
        target: ListNotificationTarget::List,
        row_key: None,
    };
    let _ = app.emit("list-notification-open", opened);
    focus_main_window(app.clone());
}

/// Shows a notification for rows of the notifications list that have no notification of their
/// own: contact requests, join requests, ownership offers, sync problems, backup failures, and
/// updates. Labels come from the frontend catalog; opening it emits `list-notification-open` with
/// the target and the row key, and raises the main window.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn show_list_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    open_label: String,
    target: ListNotificationTarget,
    row_key: Option<String>,
    play_sound: bool,
    app_sounds: State<'_, AppSoundState>,
) -> Result<(), String> {
    if !target.is_valid() {
        return Err("List notification names an invalid invitation id".to_owned());
    }
    if row_key.as_deref().is_some_and(|key| !is_list_row_key(key)) {
        return Err("List notification names an invalid row key".to_owned());
    }
    let is_app_update = target == ListNotificationTarget::AppUpdate;
    let opened = ListNotificationOpen { target, row_key };
    if play_sound {
        app_sounds.play(AppSound::EventNotification);
    }
    let open_label =
        bounded_notification_text(open_label.trim(), MAX_CHAT_NOTIFICATION_ACTION_CHARS);
    let mut notification = notification_with_text(
        &title,
        "Ganbaru",
        (!body.trim().is_empty()).then_some(body.as_str()),
    );
    notification.appname("Ganbaru").timeout(15_000);
    if !open_label.is_empty() {
        notification.action("open", &open_label);
    }
    apply_linux_notification_hints(&mut notification, None, true, true);
    let on_action = move |action: &str| {
        if action == "open" || action == "default" {
            let _ = app.emit("list-notification-open", opened);
            focus_main_window(app);
        }
    };
    let error_context = "Failed to show list notification";
    // A newer version takes the place of the notification of an older one where the system allows it.
    #[cfg(target_os = "linux")]
    if is_app_update {
        spawn_linux_notification(
            notification,
            Some(&APP_UPDATE_NOTIFICATION),
            error_context,
            on_action,
        );
        return Ok(());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = is_app_update;
    spawn_notification(notification, error_context, on_action);
    Ok(())
}

#[tauri::command]
pub fn show_project_task_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    project_id: String,
    task_id: String,
    play_sound: Option<bool>,
    app_sounds: State<'_, AppSoundState>,
) {
    if play_sound.unwrap_or(true) {
        app_sounds.play(AppSound::EventNotification);
    }
    let mut notification = notification_with_text(&title, "Task reminder", Some(&body));
    notification
        .appname("Ganbaru")
        .action("open", "Open task")
        .timeout(15_000);
    apply_linux_notification_hints(&mut notification, Some("reminder"), true, true);
    spawn_notification(
        notification,
        "Failed to show project task notification",
        move |action| {
            if action == "open" || action == "default" {
                let _ = app.emit(
                    "project-task-notification-open",
                    ProjectTaskNotificationOpenPayload {
                        project_id,
                        task_id,
                    },
                );
                focus_main_window(app);
            }
        },
    );
}

/// Payload of `quick-note-notification-open`: the Quick note whose reminder was opened.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuickNoteNotificationOpenPayload {
    note_id: String,
}

/// Longest Quick note id a reminder notice accepts, matching the Quick notes store.
const MAX_QUICK_NOTE_ID_BYTES: usize = 128;

/// Shows a Quick note reminder. Labels come from the frontend catalog; opening it emits
/// `quick-note-notification-open` with the note id and raises the main window.
#[tauri::command]
pub fn show_quick_note_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    open_label: String,
    note_id: String,
    play_sound: Option<bool>,
    app_sounds: State<'_, AppSoundState>,
) -> Result<(), String> {
    if note_id.trim().is_empty() || note_id.len() > MAX_QUICK_NOTE_ID_BYTES {
        return Err("Quick note notification names no note id".to_owned());
    }
    if play_sound.unwrap_or(true) {
        app_sounds.play(AppSound::EventNotification);
    }
    let open_label =
        bounded_notification_text(open_label.trim(), MAX_CHAT_NOTIFICATION_ACTION_CHARS);
    let mut notification = notification_with_text(&title, "Quick note reminder", Some(&body));
    notification.appname("Ganbaru").timeout(15_000);
    if !open_label.is_empty() {
        notification.action("open", &open_label);
    }
    apply_linux_notification_hints(&mut notification, Some("reminder"), true, true);
    spawn_notification(
        notification,
        "Failed to show Quick note notification",
        move |action| {
            if action == "open" || action == "default" {
                let _ = app.emit(
                    "quick-note-notification-open",
                    QuickNoteNotificationOpenPayload { note_id },
                );
                focus_main_window(app);
            }
        },
    );
    Ok(())
}

#[tauri::command]
pub fn show_benchmark_notification(
    app: tauri::AppHandle,
    title: String,
    body: String,
    app_sounds: State<'_, AppSoundState>,
) {
    app_sounds.play(AppSound::EventNotification);
    let mut notification = notification_with_text(&title, "Benchmark finished", Some(&body));
    notification
        .action("show_summary", "Show summary")
        .timeout(10_000)
        .id(9002);
    apply_linux_notification_hints(&mut notification, None, false, true);
    spawn_notification(
        notification,
        "Failed to show benchmark notification",
        move |action| {
            if action == "show_summary" || action == "default" {
                focus_main_window(app);
            }
        },
    );
}

/// Longest app or limit name a distraction notification quotes.
const MAX_DISTRACTION_NAME_CHARS: usize = 80;

/// First line of a distraction app or limit name, bounded, or `fallback` when it is blank.
fn distraction_notification_name(value: &str, fallback: &str) -> String {
    let name = value.lines().next().unwrap_or("").trim();
    if name.is_empty() {
        fallback.to_string()
    } else {
        bounded_notification_text(name, MAX_DISTRACTION_NAME_CHARS)
    }
}

pub(crate) fn show_distractions_desktop_block_notification(
    app: tauri::AppHandle,
    app_name: String,
    app_sounds: State<'_, AppSoundState>,
) {
    app_sounds.play(AppSound::EventNotification);
    let app_name = distraction_notification_name(&app_name, "The blocked app");
    let body = format!(
        "{app_name} was closed because it is blocked by your desktop rules. Change this in Settings > Distractions > Desktop apps (or click this notification)"
    );
    let summary = "App closed by Ganbaru";
    let mut notification = notification_with_text(summary, summary, Some(&body));
    notification
        .appname("Ganbaru")
        .action("default", "Open desktop apps")
        .timeout(10_000);
    apply_linux_notification_hints(&mut notification, Some("device"), true, true);
    spawn_notification(
        notification,
        "Failed to show distraction desktop block notification",
        move |action| {
            if action == "default" {
                let _ = app.emit("distractions-open-desktop-settings", ());
                focus_main_window(app);
            }
        },
    );
}

pub(crate) fn show_distractions_desktop_limit_notification(
    app: tauri::AppHandle,
    app_name: String,
    limit_name: String,
    app_sounds: State<'_, AppSoundState>,
) {
    app_sounds.play(AppSound::EventNotification);
    let app_name = distraction_notification_name(&app_name, "The app");
    let limit_name = distraction_notification_name(&limit_name, "a usage limit");
    let body = format!(
        "{app_name} was closed because {limit_name} reached its limit. Change this in Settings > Distractions > Limits (or click this notification)"
    );
    let summary = "Usage limit reached";
    let mut notification = notification_with_text(summary, summary, Some(&body));
    notification
        .appname("Ganbaru")
        .action("default", "Open limits")
        .timeout(10_000);
    apply_linux_notification_hints(&mut notification, Some("device"), true, true);
    spawn_notification(
        notification,
        "Failed to show distraction desktop limit notification",
        move |action| {
            if action == "default" {
                let _ = app.emit("distractions-open-limits-settings", ());
                focus_main_window(app);
            }
        },
    );
}

/// Desktop alerts are emitted only from an accepted native Focus presentation.
pub(crate) enum NativeFocusAlert {
    Ending {
        title: String,
        extend_label: Option<String>,
        remaining_ms: i64,
    },
    Paused {
        title: String,
        body: String,
        resume_label: String,
        dismiss_label: String,
    },
}

/// Focus alerts that may listen for an action at once; further ones show without action buttons.
#[cfg(any(target_os = "linux", target_os = "windows"))]
static FOCUS_ALERT_ACTIONS: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| std::sync::Arc::new(tokio::sync::Semaphore::new(2)));
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const FOCUS_EXTENSION_SECONDS: i64 = 180;
const PAUSED_ALERT_TIMEOUT_MS: i64 = 15_000;

#[derive(Clone, Copy)]
#[cfg(any(target_os = "linux", target_os = "windows", test))]
enum NativeFocusAlertActions {
    Ending { allow_extension: bool },
    Paused,
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
impl NativeFocusAlertActions {
    fn intent(self, action: &str) -> Option<ganbaru_pomodoro::FocusIntent> {
        match (self, action) {
            (
                Self::Ending {
                    allow_extension: true,
                },
                "add_time",
            ) => Some(ganbaru_pomodoro::FocusIntent::ExtendFocus {
                seconds: FOCUS_EXTENSION_SECONDS,
            }),
            (Self::Paused, "resume") => Some(ganbaru_pomodoro::FocusIntent::Resume),
            (Self::Paused, "stop_asking") => {
                Some(ganbaru_pomodoro::FocusIntent::DismissPausedPrompts)
            }
            _ => None,
        }
    }
}

/// Applies the Focus control a notification response picked, after raising the main window for a
/// body click, only while the presentation that showed the alert is current.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn answer_native_focus_alert(
    app: &tauri::AppHandle,
    context: &crate::pomodoro::native_runtime::FocusNativeContext,
    actions: NativeFocusAlertActions,
    response: &notify_rust::NotificationResponse,
) {
    let Some(action) = response_action(response) else {
        return;
    };
    if action == "default"
        && crate::pomodoro::native_runtime::presentation_is_current(
            app,
            context.vault_generation,
            context.revision,
        )
    {
        focus_main_window(app.clone());
    }
    if let Some(intent) = actions.intent(action)
        && let Err(error) =
            crate::pomodoro::native_runtime::native_control_in_context(app, intent, context.clone())
    {
        eprintln!("Native Focus notification action: {error}");
    }
}

/// Show localized text and bind supported actions to the displayed native run and phase.
///
/// Linux and Windows offer the action buttons while a Focus alert slot is free; otherwise the
/// alert still shows, without buttons.
pub(crate) fn show_native_focus_alert(
    app: tauri::AppHandle,
    context: crate::pomodoro::native_runtime::FocusNativeContext,
    alert: NativeFocusAlert,
) -> Result<(), String> {
    if !crate::pomodoro::native_runtime::presentation_is_current(
        &app,
        context.vault_generation,
        context.revision,
    ) {
        return Err("Native Focus alert was superseded or expired".into());
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let actions = match &alert {
        NativeFocusAlert::Ending { extend_label, .. } => NativeFocusAlertActions::Ending {
            allow_extension: extend_label.is_some(),
        },
        NativeFocusAlert::Paused { .. } => NativeFocusAlertActions::Paused,
    };
    let mut notification = Notification::new();
    notification.appname("Ganbaru");
    let timeout_ms = match alert {
        NativeFocusAlert::Ending {
            title,
            extend_label,
            remaining_ms,
        } => {
            set_notification_text(&mut notification, &title, "Focus", None);
            notification.id(9001);
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            if let Some(label) = extend_label {
                notification.action("add_time", &label);
            }
            #[cfg(not(any(target_os = "linux", target_os = "windows")))]
            let _ = extend_label;
            remaining_ms.clamp(1, i32::MAX as i64)
        }
        NativeFocusAlert::Paused {
            title,
            body,
            resume_label,
            dismiss_label,
        } => {
            set_notification_text(&mut notification, &title, "Focus", Some(&body));
            notification.id(9003);
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            notification
                .action("resume", &resume_label)
                .action("stop_asking", &dismiss_label);
            #[cfg(not(any(target_os = "linux", target_os = "windows")))]
            let _ = (resume_label, dismiss_label);
            PAUSED_ALERT_TIMEOUT_MS
        }
    };
    notification.timeout(timeout_ms as i32);
    apply_linux_notification_hints(&mut notification, Some("reminder"), true, true);
    if !crate::pomodoro::native_runtime::presentation_is_current(
        &app,
        context.vault_generation,
        context.revision,
    ) {
        return Err("Native Focus alert context changed before publication".into());
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let action_slot = reserve_action_wait(&FOCUS_ALERT_ACTIONS, &mut notification);
    let handle = notification
        .show()
        .map_err(|error| format!("Show native Focus alert: {error}"))?;
    #[cfg(target_os = "linux")]
    if let Some(action_slot) = action_slot {
        tauri::async_runtime::spawn(async move {
            let _slot = action_slot;
            let wait = handle.wait_for_action_async(|response| {
                answer_native_focus_alert(&app, &context, actions, response);
            });
            if tokio::time::timeout(std::time::Duration::from_millis(timeout_ms as u64), wait)
                .await
                .is_err()
            {
                handle.close_async().await;
            }
        });
    }
    #[cfg(target_os = "windows")]
    if let Some(action_slot) = action_slot {
        tauri::async_runtime::spawn_blocking(move || {
            let _slot = action_slot;
            let waited =
                handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
                    answer_native_focus_alert(&app, &context, actions, response);
                });
            if let Err(error) = waited {
                eprintln!("Native Focus notification action: {error}");
            }
        });
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let _ = (handle, timeout_ms);
    Ok(())
}

#[cfg(test)]
mod notification_bounds_tests {
    use super::*;

    #[test]
    fn notification_text_is_bounded_before_markup_is_escaped() {
        let long_title = format!(
            "{}\nsecond line",
            "<".repeat(MAX_NOTIFICATION_SUMMARY_CHARS * 4)
        );
        let summary = notification_summary(&long_title, "Calendar event");
        assert_eq!(
            summary,
            format!(
                "{}{NOTIFICATION_TRUNCATION_MARK}",
                "<".repeat(MAX_NOTIFICATION_SUMMARY_CHARS - 1)
            ),
            "only the first line is kept, as plain text"
        );
        let markup = "<".repeat(MAX_NOTIFICATION_BODY_CHARS * 2);
        let expected = format!(
            "{}{NOTIFICATION_TRUNCATION_MARK}",
            "<".repeat(MAX_NOTIFICATION_BODY_CHARS - 1)
        );
        assert_eq!(
            notification_body(&markup),
            if BODY_MARKUP {
                escape_notification_markup(&expected)
            } else {
                expected
            },
            "the body is bounded before escaping, so no entity is split"
        );
        assert_eq!(
            notification_summary(" \n title", "Task reminder"),
            "Task reminder"
        );

        let body = notification_body(&"\u{e9}".repeat(MAX_NOTIFICATION_BODY_CHARS + 1));
        assert_eq!(body.chars().count(), MAX_NOTIFICATION_BODY_CHARS);
        assert!(body.ends_with(NOTIFICATION_TRUNCATION_MARK));
        assert_eq!(
            notification_body("a & b"),
            if BODY_MARKUP { "a &amp; b" } else { "a & b" }
        );
        assert_eq!(
            distraction_notification_name(&"x".repeat(200), "The app")
                .chars()
                .count(),
            MAX_DISTRACTION_NAME_CHARS
        );
        assert_eq!(distraction_notification_name("\n", "The app"), "The app");
    }

    #[test]
    fn every_notification_sets_its_text_through_the_escaping_builder() {
        let notification = notification_with_text(
            "R&D <b>review</b>\nsecond line",
            "Focus",
            Some("<a href=\"https://example.com\"><img src=\"x\"/></a> & more"),
        );
        assert_eq!(notification.summary, "R&D <b>review</b>");
        if BODY_MARKUP {
            assert_eq!(
                notification.body,
                "&lt;a href=\"https://example.com\"&gt;&lt;img src=\"x\"/&gt;&lt;/a&gt; &amp; more"
            );
        }

        let source = include_str!("desktop.rs");
        let production = source
            .split_once("#[cfg(test)]")
            .map_or(source, |(production, _)| production);
        for setter in [".summary(", ".body("] {
            assert_eq!(
                production.matches(setter).count(),
                1,
                "{setter} is called only by set_notification_text"
            );
        }
    }

    #[test]
    fn list_notification_targets_use_the_frontend_wire_shape_and_check_invitation_ids() {
        let parse = |value: serde_json::Value| -> ListNotificationTarget {
            serde_json::from_value(value).unwrap()
        };
        assert_eq!(
            parse(serde_json::json!({ "kind": "list" })),
            ListNotificationTarget::List
        );
        assert_eq!(
            parse(serde_json::json!({ "kind": "appUpdate" })),
            ListNotificationTarget::AppUpdate
        );
        assert_eq!(
            parse(serde_json::json!({ "kind": "settings", "section": "about" })),
            ListNotificationTarget::Settings {
                section: ListNotificationSettingsSection::About
            }
        );
        assert_eq!(
            parse(serde_json::json!({ "kind": "settings", "section": "agents" })),
            ListNotificationTarget::Settings {
                section: ListNotificationSettingsSection::Agents
            }
        );
        let invitation = parse(serde_json::json!({
            "kind": "invitations",
            "invitationId": "0123456789abcdef0123456789abcdef",
        }));
        assert!(invitation.is_valid());
        assert!(
            parse(serde_json::json!({ "kind": "invitations", "invitationId": null })).is_valid()
        );
        assert!(
            !parse(serde_json::json!({ "kind": "invitations", "invitationId": "../x" })).is_valid()
        );
        assert!(
            serde_json::from_value::<ListNotificationTarget>(
                serde_json::json!({ "kind": "settings", "section": "chat" })
            )
            .is_err()
        );
    }

    #[test]
    fn list_notification_open_carries_a_bounded_printable_row_key() {
        assert!(is_list_row_key("message:mention:conversation-1"));
        assert!(!is_list_row_key(""));
        assert!(!is_list_row_key("message\nkey"));
        assert!(!is_list_row_key(&"k".repeat(MAX_LIST_ROW_KEY_BYTES + 1)));
        let opened = ListNotificationOpen {
            target: ListNotificationTarget::Contacts,
            row_key: Some("contact:1".to_owned()),
        };
        assert_eq!(
            serde_json::to_value(opened).unwrap(),
            serde_json::json!({ "target": { "kind": "contacts" }, "rowKey": "contact:1" })
        );
    }

    #[test]
    fn chat_notification_targets_use_the_frontend_wire_shape() {
        let assignment: ChatNotificationTarget = serde_json::from_value(serde_json::json!({
            "kind": "assignment",
            "projectId": "project-1",
            "channelId": "channel-1",
            "replyThreadId": "thread-1",
            "assignmentId": "assignment-1",
        }))
        .unwrap();
        assert_eq!(
            assignment,
            ChatNotificationTarget::Assignment {
                project_id: "project-1".to_owned(),
                channel_id: "channel-1".to_owned(),
                reply_thread_id: "thread-1".to_owned(),
                assignment_id: "assignment-1".to_owned(),
            }
        );
        assert_eq!(
            serde_json::to_value(&assignment).unwrap()["replyThreadId"],
            "thread-1"
        );
        let list: ChatNotificationTarget =
            serde_json::from_value(serde_json::json!({ "kind": "notifications" })).unwrap();
        assert_eq!(list, ChatNotificationTarget::Notifications);
        assert!(
            serde_json::from_value::<ChatNotificationTarget>(
                serde_json::json!({ "kind": "thread" })
            )
            .is_err()
        );
    }

    #[test]
    fn chat_notification_targets_refuse_empty_or_oversized_ids() {
        let target = |assignment_id: String| ChatNotificationTarget::Assignment {
            project_id: "project-1".to_owned(),
            channel_id: "channel-1".to_owned(),
            reply_thread_id: "thread-1".to_owned(),
            assignment_id,
        };
        assert!(target("a".repeat(MAX_CHAT_NOTIFICATION_ID_BYTES)).is_valid());
        assert!(!target("a".repeat(MAX_CHAT_NOTIFICATION_ID_BYTES + 1)).is_valid());
        assert!(!target(String::new()).is_valid());
        assert!(ChatNotificationTarget::Notifications.is_valid());
    }

    #[test]
    fn a_message_target_reads_the_wire_shape_and_needs_a_channel_for_a_reply_thread() {
        let direct: ChatNotificationTarget = serde_json::from_value(serde_json::json!({
            "kind": "message",
            "projectId": "project-1",
            "conversationId": "conversation-1",
            "channelId": null,
            "replyThreadId": null,
            "itemId": "item-1",
            "title": "Bob",
        }))
        .unwrap();
        assert!(direct.is_valid());
        let message = |channel_id: Option<&str>, reply_thread_id: Option<&str>, item_id: &str| {
            ChatNotificationTarget::Message {
                project_id: "project-1".to_owned(),
                conversation_id: "conversation-1".to_owned(),
                channel_id: channel_id.map(str::to_owned),
                reply_thread_id: reply_thread_id.map(str::to_owned),
                item_id: item_id.to_owned(),
                title: None,
            }
        };
        assert!(message(Some("channel-1"), Some("thread-1"), "item-1").is_valid());
        assert!(!message(None, Some("thread-1"), "item-1").is_valid());
        assert!(!message(Some(""), None, "item-1").is_valid());
        assert!(!message(Some("channel-1"), None, "").is_valid());
    }

    #[test]
    fn notifications_beyond_the_wait_limit_show_without_actions() {
        let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_NOTIFICATION_ACTION_WAITS));
        let mut held = Vec::new();
        for _ in 0..MAX_NOTIFICATION_ACTION_WAITS {
            let mut notification = Notification::new();
            notification.action("open", "Open");
            held.push(reserve_action_wait(&slots, &mut notification).expect("slot should be free"));
            assert_eq!(notification.actions.len(), 2);
        }

        let mut overflow = Notification::new();
        overflow.action("open", "Open");
        assert!(reserve_action_wait(&slots, &mut overflow).is_none());
        assert!(overflow.actions.is_empty());

        held.pop();
        let mut later = Notification::new();
        later.action("open", "Open");
        assert!(reserve_action_wait(&slots, &mut later).is_some());
        assert_eq!(later.actions.len(), 2);
    }

    #[test]
    fn an_unanswered_notification_frees_its_action_slot_after_the_wait_limit() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("build paused runtime");
        runtime.block_on(async {
            let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
            let mut notification = Notification::new();
            notification.action("open", "Open");
            let slot = reserve_action_wait(&slots, &mut notification).expect("slot should be free");
            let started = tokio::time::Instant::now();

            listen_for_action(slot, std::future::pending()).await;

            assert_eq!(started.elapsed(), NOTIFICATION_ACTION_WAIT);
            assert_eq!(slots.available_permits(), 1);
        });
    }
}

#[cfg(test)]
mod focus_alert_tests {
    use super::*;

    #[test]
    fn alerts_admit_only_actions_offered_for_the_displayed_mode_and_extension_state() {
        let warning = NativeFocusAlertActions::Ending {
            allow_extension: true,
        };
        assert!(matches!(
            warning.intent("add_time"),
            Some(ganbaru_pomodoro::FocusIntent::ExtendFocus {
                seconds: FOCUS_EXTENSION_SECONDS
            })
        ));
        assert!(warning.intent("resume").is_none());
        assert!(warning.intent("stop_asking").is_none());
        assert!(
            NativeFocusAlertActions::Ending {
                allow_extension: false
            }
            .intent("add_time")
            .is_none()
        );
        assert!(matches!(
            NativeFocusAlertActions::Paused.intent("resume"),
            Some(ganbaru_pomodoro::FocusIntent::Resume)
        ));
        assert!(matches!(
            NativeFocusAlertActions::Paused.intent("stop_asking"),
            Some(ganbaru_pomodoro::FocusIntent::DismissPausedPrompts)
        ));
        assert!(NativeFocusAlertActions::Paused.intent("add_time").is_none());
        for action in ["default", "unknown", "stop", ""] {
            assert!(NativeFocusAlertActions::Paused.intent(action).is_none());
            assert!(warning.intent(action).is_none());
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn notification_responses_map_to_action_keys() {
        use notify_rust::{CloseReason, NotificationResponse};

        assert_eq!(
            response_action(&NotificationResponse::Default),
            Some("default")
        );
        assert_eq!(
            response_action(&NotificationResponse::Action("resume".into())),
            Some("resume")
        );
        assert_eq!(
            response_action(&NotificationResponse::Reply("text".into())),
            None
        );
        assert_eq!(
            response_action(&NotificationResponse::Closed(CloseReason::Dismissed)),
            None
        );
    }
}

#[cfg(test)]
mod replacing_notification_tests {
    use super::*;

    #[test]
    fn each_notification_replaces_the_latest_shown_one_and_only_the_latest_acts() {
        let replacing = ReplacingNotification::new();
        let (first_turn, replaced) = replacing.begin();
        assert_eq!(
            replaced, None,
            "nothing is shown yet, so nothing is replaced"
        );
        replacing.shown(first_turn, 41);

        let (second_turn, replaced) = replacing.begin();
        assert_eq!(replaced, Some(41));
        assert!(!replacing.is_current(first_turn));
        assert!(replacing.is_current(second_turn));

        let (third_turn, _) = replacing.begin();
        replacing.shown(second_turn, 52);
        let (_, replaced) = replacing.begin();
        assert_eq!(
            replaced,
            Some(41),
            "a show that finished after a newer one began does not take its place"
        );
        assert!(!replacing.is_current(third_turn));
    }
}
