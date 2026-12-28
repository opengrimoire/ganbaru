//! Reads what the phone may announce from the active vault: unread Chat notices and Notes
//! mentions, their switches, and the quiet state. `ganbaru_notifications::phone` decides what to
//! post and keeps the announced store.

use crate::chat::organization::notices::{ChatPersonalNotice, ChatPersonalNoticeKind};
use ganbaru_notifications::phone::{
    Candidates, ChatNotice, ChatNoticeKind, Delivery, NoteCandidate, PhoneNotices,
};
use serde_json::Value;
use std::path::Path;

const NOTES_MENTIONS_ENABLED: &str = "preferences.notesMentionNotificationsEnabled";
const NOTES_USER_MENTIONS_ENABLED: &str = "preferences.notesUserMentionNotificationsEnabled";
const NOTES_INCLUDE_CONTENT: &str = "preferences.notesNotificationIncludeContent";

fn chat_candidate(notice: ChatPersonalNotice) -> ChatNotice {
    ChatNotice {
        item_id: notice.item_id,
        conversation_id: notice.conversation_id,
        kind: match notice.kind {
            ChatPersonalNoticeKind::Mention => ChatNoticeKind::Mention,
            ChatPersonalNoticeKind::Direct => ChatNoticeKind::Direct,
        },
        project_name: notice.project_name,
        channel_name: notice.channel_name,
        author_name: notice.author_name,
        preview: notice.preview,
        unread_count: notice.unread_count,
    }
}

fn flag(view: &Value, path: &str, default: bool) -> bool {
    crate::vault::preferences::value_at(view, path)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

/// Reads the candidates, switches, and quiet state of the active vault of `config_dir`.
async fn read_candidates(config_dir: &Path) -> Result<(String, Candidates, bool), String> {
    let vault_id = crate::vault::active_vault_id_in(config_dir)?;
    let pool = crate::db::connect_vault_in(crate::db::vault_pools(), config_dir).await?;
    let view = crate::vault::preferences::view_in(&pool, config_dir, &vault_id).await?;
    let behavior = crate::vault::preferences::chat_behavior::behavior_from_view(&view);
    let chat = crate::chat::organization::notices::personal_notices_now(&pool)
        .await
        .map_err(|error| format!("read Chat notices: {}", error.message))?
        .into_iter()
        .map(chat_candidate)
        .collect();
    let notes = ganbaru_people::notes::recent_mentions(&pool)
        .await?
        .into_iter()
        .map(|mention| NoteCandidate {
            id: mention.notification.id().to_owned(),
            author_name: mention.author_name.clone(),
            page_title: mention.notification.page_title().to_owned(),
            project_name: mention.notification.project_name().map(str::to_owned),
            text: mention.notification.source_text().to_owned(),
        })
        .collect();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        });
    let activity = match ganbaru_pomodoro::focus_read_execution_snapshot(&pool, now_ms).await {
        Ok(snapshot) => ganbaru_pomodoro::focus_phase_activity_of(Some(&snapshot)),
        Err(error) => {
            eprintln!("phone notifications Focus read: {error}");
            None
        }
    };
    let quiet_periods =
        crate::chat::device_state::quiet_periods_in(config_dir).unwrap_or_else(|error| {
            eprintln!("phone notifications quiet windows: {error}");
            Default::default()
        });
    let quiet = crate::chat::quiet_periods::quiet_at(&quiet_periods, activity, now_ms)
        .unwrap_or_else(|error| {
            eprintln!("phone notifications quiet state: {}", error.message);
            false
        });
    let candidates = Candidates {
        chat,
        chat_enabled: behavior.notify_waiting_for_you,
        chat_content: behavior.notification_include_content,
        notes,
        notes_enabled: flag(&view, NOTES_MENTIONS_ENABLED, true)
            && flag(&view, NOTES_USER_MENTIONS_ENABLED, true),
        notes_content: flag(&view, NOTES_INCLUDE_CONTENT, false),
    };
    Ok((vault_id, candidates, quiet))
}

/// Reads the active vault of `config_dir` and returns what to post, updating the announced
/// store. Posts nothing while the app is in the foreground.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) async fn collect(config_dir: &Path) -> Result<PhoneNotices, String> {
    let (vault_id, candidates, quiet) = read_candidates(config_dir).await?;
    let delivery = if ganbaru_sync_replica::service::app_in_foreground() {
        Delivery::MarkSeen
    } else if quiet {
        Delivery::Hold
    } else {
        Delivery::Announce
    };
    ganbaru_notifications::phone::announce(config_dir, &vault_id, &candidates, delivery)
}

/// Marks every row unread now as announced, as when the app leaves the foreground.
pub(crate) async fn mark_seen(config_dir: &Path) -> Result<(), String> {
    let (vault_id, candidates, _) = read_candidates(config_dir).await?;
    ganbaru_notifications::phone::mark_seen(config_dir, &vault_id, &candidates)
}
