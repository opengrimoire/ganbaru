//! Android system notifications for the rows of the notifications list: Chat mentions and direct
//! messages, and Notes mentions of the local person.
//!
//! A background pass, which may run while the app is closed, collects them after it syncs. Each
//! message or mention is announced once: when it is posted, when the app is in the foreground,
//! when its switch is off, or when the app leaves the foreground with it unread. While quiet
//! windows or a Focus phase keep the device quiet, new ones wait and are posted afterwards if
//! they are still unread. A missing announced store, or one of another vault, is a silent
//! baseline, so the first pass after install or a vault switch posts nothing.
//!
//! The pass has no webview, so the localized text comes from a labels file the app writes in
//! the app config directory whenever its language is known.

use crate::chat::organization::notices::{ChatPersonalNotice, ChatPersonalNoticeKind};
use ganbaru_atomic_files::FileAccess;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The labels file in the app config directory.
const LABELS_FILE: &str = "phone-notification-labels.json";
/// The announced store in the app config directory.
const ANNOUNCED_FILE: &str = "phone-notifications.json";
const LABELS_VERSION: u32 = 1;
const ANNOUNCED_VERSION: u32 = 1;
/// How many announced keys the store keeps; current candidates are kept first.
const MAX_ANNOUNCED_KEYS: usize = 512;
/// The largest labels or announced file read.
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// The longest label template, in characters.
const MAX_LABEL_CHARS: usize = 200;
/// The longest notification body, in characters.
const MAX_BODY_CHARS: usize = 240;
/// The prefix of every tag this module posts, so the app can find and cancel them.
pub(crate) const TAG_PREFIX: &str = "ganbaru-notice:";

const NOTES_MENTIONS_ENABLED: &str = "preferences.notesMentionNotificationsEnabled";
const NOTES_USER_MENTIONS_ENABLED: &str = "preferences.notesUserMentionNotificationsEnabled";
const NOTES_INCLUDE_CONTENT: &str = "preferences.notesNotificationIncludeContent";

/// Serializes reads and writes of the announced store within the process.
static ANNOUNCED_LOCK: Mutex<()> = Mutex::new(());

/// Localized templates for phone notifications. `{author}`, `{channel}`, `{count}`, and `{page}`
/// are replaced once, so text a person wrote is never read as a placeholder.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PhoneLabels {
    pub(crate) version: u32,
    /// One direct message: `{author}`.
    pub(crate) direct_title: String,
    /// One mention: `{author}`, `{channel}`.
    pub(crate) mention_title: String,
    /// Several direct messages from one person: `{author}`, `{count}`.
    pub(crate) direct_from: String,
    /// Several mentions by one person: `{author}`, `{count}`, `{channel}`.
    pub(crate) mention_from: String,
    /// Direct messages from several people: `{count}`.
    pub(crate) direct_many: String,
    /// Mentions by several people: `{count}`, `{channel}`.
    pub(crate) mention_many: String,
    /// The body when message content stays out of notifications.
    pub(crate) message_body: String,
    pub(crate) unknown_author: String,
    /// A Notes mention: `{author}`.
    pub(crate) note_mention: String,
    pub(crate) note_mention_unknown: String,
    pub(crate) untitled_page: String,
    /// The body of a Notes mention when content stays out of notifications: `{page}`.
    pub(crate) note_private_body: String,
    /// The Android notification channel's name and description.
    pub(crate) channel_name: String,
    pub(crate) channel_description: String,
}

impl PhoneLabels {
    fn fields(&self) -> [&str; 14] {
        [
            &self.direct_title,
            &self.mention_title,
            &self.direct_from,
            &self.mention_from,
            &self.direct_many,
            &self.mention_many,
            &self.message_body,
            &self.unknown_author,
            &self.note_mention,
            &self.note_mention_unknown,
            &self.untitled_page,
            &self.note_private_body,
            &self.channel_name,
            &self.channel_description,
        ]
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != LABELS_VERSION {
            return Err(format!(
                "phone notification labels version {}",
                self.version
            ));
        }
        for field in self.fields() {
            if field.trim().is_empty() || field.chars().count() > MAX_LABEL_CHARS {
                return Err("a phone notification label is empty or too long".to_owned());
            }
        }
        Ok(())
    }
}

/// One system notification to post.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PhoneNotice {
    /// Posting again with the same tag replaces the notification.
    pub(crate) tag: String,
    pub(crate) title: String,
    pub(crate) body: String,
    /// The project the row belongs to, `None` outside projects.
    pub(crate) sub_text: Option<String>,
}

/// What one background pass asks Android to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PhoneNotices {
    pub(crate) channel_name: String,
    pub(crate) channel_description: String,
    pub(crate) items: Vec<PhoneNotice>,
    /// Tags of every row still unread. A posted notification whose tag is missing was read
    /// elsewhere, so the phone removes it.
    pub(crate) current_tags: Vec<String>,
}

/// A Notes mention that may become a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteCandidate {
    pub(crate) id: String,
    pub(crate) author_name: Option<String>,
    pub(crate) page_title: String,
    pub(crate) project_name: Option<String>,
    pub(crate) text: String,
}

/// The rows a pass may announce and the switches that apply to them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Candidates {
    /// Unread Chat notices, newest first.
    pub(crate) chat: Vec<ChatPersonalNotice>,
    pub(crate) chat_enabled: bool,
    pub(crate) chat_content: bool,
    /// Recent Notes mentions, newest first.
    pub(crate) notes: Vec<NoteCandidate>,
    pub(crate) notes_enabled: bool,
    pub(crate) notes_content: bool,
}

/// What a pass does with new rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    /// Post the new rows whose switch is on.
    Announce,
    /// The device is quiet: post nothing and keep new rows for later.
    Hold,
    /// The person sees the app: mark every row announced without posting.
    MarkSeen,
}

/// The announced store: keys of rows already announced in one vault.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AnnouncedStore {
    version: u32,
    vault_id: String,
    keys: Vec<String>,
}

fn message_key(notice: &ChatPersonalNotice) -> String {
    format!("message:{}", notice.item_id)
}

fn note_key(note: &NoteCandidate) -> String {
    format!("note:{}", note.id)
}

fn chat_tag(conversation_id: &str) -> String {
    format!("{TAG_PREFIX}chat:{conversation_id}")
}

fn note_tag(id: &str) -> String {
    format!("{TAG_PREFIX}note:{id}")
}

/// Replaces each `{name}` of `values` in `template` in one pass. Unknown braces stay as written.
fn render(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let replaced = after.find('}').and_then(|end| {
            let name = &after[..end];
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (end, *value))
        });
        match replaced {
            Some((end, value)) => {
                out.push_str(value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn clip(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => format!("{}…", text[..index].trim_end()),
        None => text.to_owned(),
    }
}

/// How many unread notices `unread` stands for: the count each kind carries, since a read loads
/// only the newest notices of a busy conversation.
fn unread_total(unread: &[&ChatPersonalNotice]) -> u32 {
    [
        ChatPersonalNoticeKind::Mention,
        ChatPersonalNoticeKind::Direct,
    ]
    .into_iter()
    .map(|kind| {
        let loaded = unread.iter().filter(|notice| notice.kind == kind);
        let shown = u32::try_from(loaded.clone().count()).unwrap_or(u32::MAX);
        loaded
            .map(|notice| notice.unread_count)
            .fold(shown, u32::max)
    })
    .fold(0, u32::saturating_add)
}

/// The notification of one Chat conversation, counting its unread notices.
fn chat_notice(
    unread: &[&ChatPersonalNotice],
    include_content: bool,
    labels: &PhoneLabels,
) -> Option<PhoneNotice> {
    let newest = unread.first()?;
    let author = |notice: &ChatPersonalNotice| {
        notice
            .author_name
            .clone()
            .unwrap_or_else(|| labels.unknown_author.clone())
    };
    let authors: BTreeSet<String> = unread.iter().map(|notice| author(notice)).collect();
    let total = unread_total(unread);
    let count = total.to_string();
    let channel = newest.channel_name.as_deref();
    let newest_author = author(newest);
    let mention = newest.kind == ChatPersonalNoticeKind::Mention && channel.is_some();
    let channel = channel.unwrap_or_default();
    let values = [
        ("author", newest_author.as_str()),
        ("channel", channel),
        ("count", count.as_str()),
    ];
    // Unloaded notices may have other authors, so only a fully loaded group names one author.
    let one_author =
        authors.len() == 1 && usize::try_from(total).is_ok_and(|total| total == unread.len());
    let template = match (total, one_author, mention) {
        (1, _, true) => &labels.mention_title,
        (1, _, false) => &labels.direct_title,
        (_, true, true) => &labels.mention_from,
        (_, true, false) => &labels.direct_from,
        (_, false, true) => &labels.mention_many,
        (_, false, false) => &labels.direct_many,
    };
    let preview = newest.preview.trim();
    let body = if include_content && !preview.is_empty() {
        clip(preview, MAX_BODY_CHARS)
    } else {
        labels.message_body.clone()
    };
    Some(PhoneNotice {
        tag: chat_tag(&newest.conversation_id),
        title: render(template, &values),
        body,
        sub_text: newest.project_name.clone(),
    })
}

fn note_notice(note: &NoteCandidate, include_content: bool, labels: &PhoneLabels) -> PhoneNotice {
    let title = match &note.author_name {
        Some(author) => render(&labels.note_mention, &[("author", author)]),
        None => labels.note_mention_unknown.clone(),
    };
    let page = if note.page_title.trim().is_empty() {
        labels.untitled_page.as_str()
    } else {
        note.page_title.trim()
    };
    let body = if include_content && !note.text.trim().is_empty() {
        clip(&note.text, MAX_BODY_CHARS)
    } else {
        render(&labels.note_private_body, &[("page", page)])
    };
    PhoneNotice {
        tag: note_tag(&note.id),
        title,
        body,
        sub_text: note.project_name.clone(),
    }
}

/// Decides what to post and what the store remembers afterwards. `store` is the announced store
/// as read; `None` or one of another vault makes this pass a silent baseline.
pub(crate) fn plan(
    candidates: &Candidates,
    labels: Option<&PhoneLabels>,
    store: Option<AnnouncedStore>,
    vault_id: &str,
    delivery: Delivery,
) -> (PhoneNotices, AnnouncedStore) {
    let chat_keys: Vec<String> = candidates.chat.iter().map(message_key).collect();
    let note_keys: Vec<String> = candidates.notes.iter().map(note_key).collect();
    let current: Vec<String> = chat_keys.iter().chain(&note_keys).cloned().collect();
    let mut current_tags: Vec<String> = Vec::new();
    for notice in &candidates.chat {
        let tag = chat_tag(&notice.conversation_id);
        if !current_tags.contains(&tag) {
            current_tags.push(tag);
        }
    }
    current_tags.extend(candidates.notes.iter().map(|note| note_tag(&note.id)));
    let previous = store
        .filter(|store| store.version == ANNOUNCED_VERSION && store.vault_id == vault_id)
        .map(|store| store.keys);
    let baseline = previous.is_none();
    let previous = previous.unwrap_or_default();
    let known: HashSet<&str> = previous.iter().map(String::as_str).collect();
    let mut notices = PhoneNotices {
        current_tags,
        ..PhoneNotices::default()
    };
    if let Some(labels) = labels {
        notices.channel_name = labels.channel_name.clone();
        notices.channel_description = labels.channel_description.clone();
    }
    // Keys announced by this pass, besides those already known.
    let mut announced: Vec<&String> = Vec::new();
    let mark_all = baseline || delivery == Delivery::MarkSeen;
    let fresh_chat: Vec<&ChatPersonalNotice> = candidates
        .chat
        .iter()
        .zip(&chat_keys)
        .filter(|(_, key)| !known.contains(key.as_str()))
        .map(|(notice, _)| notice)
        .collect();
    let fresh_notes: Vec<&NoteCandidate> = candidates
        .notes
        .iter()
        .zip(&note_keys)
        .filter(|(_, key)| !known.contains(key.as_str()))
        .map(|(note, _)| note)
        .collect();
    if mark_all || !candidates.chat_enabled {
        announced.extend(chat_keys.iter().filter(|key| !known.contains(key.as_str())));
    } else if delivery == Delivery::Announce {
        if let Some(labels) = labels {
            let mut conversations: BTreeMap<&str, Vec<&ChatPersonalNotice>> = BTreeMap::new();
            for notice in &candidates.chat {
                conversations
                    .entry(notice.conversation_id.as_str())
                    .or_default()
                    .push(notice);
            }
            let mut posted: HashSet<&str> = HashSet::new();
            for notice in &fresh_chat {
                let conversation = notice.conversation_id.as_str();
                if !posted.insert(conversation) {
                    continue;
                }
                if let Some(item) = chat_notice(
                    &conversations[conversation],
                    candidates.chat_content,
                    labels,
                ) {
                    notices.items.push(item);
                }
            }
        }
        announced.extend(chat_keys.iter().filter(|key| !known.contains(key.as_str())));
    }
    if mark_all || !candidates.notes_enabled {
        announced.extend(note_keys.iter().filter(|key| !known.contains(key.as_str())));
    } else if delivery == Delivery::Announce {
        if let Some(labels) = labels {
            notices.items.extend(
                fresh_notes
                    .iter()
                    .map(|note| note_notice(note, candidates.notes_content, labels)),
            );
        }
        announced.extend(note_keys.iter().filter(|key| !known.contains(key.as_str())));
    }
    let announced: HashSet<&str> = announced.into_iter().map(String::as_str).collect();
    let mut keys: Vec<String> = current
        .iter()
        .filter(|key| known.contains(key.as_str()) || announced.contains(key.as_str()))
        .cloned()
        .collect();
    let kept: HashSet<String> = keys.iter().cloned().collect();
    keys.extend(previous.into_iter().filter(|key| !kept.contains(key)));
    keys.truncate(MAX_ANNOUNCED_KEYS);
    (
        notices,
        AnnouncedStore {
            version: ANNOUNCED_VERSION,
            vault_id: vault_id.to_owned(),
            keys,
        },
    )
}

fn read_json_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match ganbaru_atomic_files::read_regular_file_capped(
        path,
        MAX_FILE_BYTES,
        ganbaru_atomic_files::FinalSymlink::Refuse,
    ) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("read {}: {error}", path.display())),
    }
}

fn write_json_file(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let bytes =
        serde_json::to_vec(value).map_err(|error| format!("encode {}: {error}", path.display()))?;
    ganbaru_atomic_files::write_file_atomically(path, &bytes, FileAccess::OwnerOnly)
        .map_err(|error| format!("write {}: {error}", path.display()))
}

fn labels_path(config_dir: &Path) -> PathBuf {
    config_dir.join(LABELS_FILE)
}

fn announced_path(config_dir: &Path) -> PathBuf {
    config_dir.join(ANNOUNCED_FILE)
}

/// The labels the app saved, `None` when there are none or they do not validate.
fn read_labels(config_dir: &Path) -> Option<PhoneLabels> {
    let bytes = read_json_file(&labels_path(config_dir)).unwrap_or_else(|error| {
        eprintln!("phone notification labels: {error}");
        None
    })?;
    let labels: PhoneLabels = serde_json::from_slice(&bytes)
        .map_err(|error| eprintln!("phone notification labels: {error}"))
        .ok()?;
    labels
        .validate()
        .map_err(|error| eprintln!("phone notification labels: {error}"))
        .ok()?;
    Some(labels)
}

/// Stores `labels` in the app config directory after validating them.
pub(crate) fn save_labels(config_dir: &Path, labels: &PhoneLabels) -> Result<(), String> {
    labels.validate()?;
    write_json_file(&labels_path(config_dir), labels)
}

/// The announced store as read; one that cannot be read or parsed reads as missing.
fn read_announced(config_dir: &Path) -> Option<AnnouncedStore> {
    let bytes = read_json_file(&announced_path(config_dir)).unwrap_or_else(|error| {
        eprintln!("phone notifications: {error}");
        None
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|error| eprintln!("phone notifications: {error}"))
        .ok()
}

fn flag(view: &Value, path: &str, default: bool) -> bool {
    crate::vault::preferences::value_at(view, path)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

/// Reads the candidates, switches, and quiet state of the active vault of `config_dir`.
async fn read_candidates(config_dir: &Path) -> Result<(String, Candidates, bool), String> {
    let vault_id = crate::vault::active_vault_id_in(config_dir)?;
    let pool = crate::db::connect_vault_for_sync_in(crate::db::vault_pools(), config_dir).await?;
    let view = crate::vault::preferences::view_in(&pool, config_dir, &vault_id).await?;
    let behavior = crate::vault::preferences::chat_behavior::behavior_from_view(&view);
    let chat = crate::chat::organization::notices::personal_notices_now(&pool)
        .await
        .map_err(|error| format!("read Chat notices: {}", error.message))?;
    let notes = crate::notes::recent_mentions(&pool)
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
        Ok(snapshot) => crate::pomodoro::native_runtime::focus_phase_activity_of(Some(&snapshot)),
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
    let labels = read_labels(config_dir);
    let _guard = ANNOUNCED_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (notices, store) = plan(
        &candidates,
        labels.as_ref(),
        read_announced(config_dir),
        &vault_id,
        delivery,
    );
    write_json_file(&announced_path(config_dir), &store)?;
    Ok(notices)
}

/// Marks every row unread now as announced, as when the app leaves the foreground.
pub(crate) async fn mark_seen(config_dir: &Path) -> Result<(), String> {
    let (vault_id, candidates, _) = read_candidates(config_dir).await?;
    let _guard = ANNOUNCED_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (_, store) = plan(
        &candidates,
        None,
        read_announced(config_dir),
        &vault_id,
        Delivery::MarkSeen,
    );
    write_json_file(&announced_path(config_dir), &store)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> PhoneLabels {
        PhoneLabels {
            version: LABELS_VERSION,
            direct_title: "{author} wrote to you".into(),
            mention_title: "{author} mentioned you in #{channel}".into(),
            direct_from: "{author} sent you {count} messages".into(),
            mention_from: "{author} mentioned you {count} times in #{channel}".into(),
            direct_many: "{count} new messages".into(),
            mention_many: "{count} mentions in #{channel}".into(),
            message_body: "Open Chat to read the message".into(),
            unknown_author: "Unknown member".into(),
            note_mention: "{author} mentioned you".into(),
            note_mention_unknown: "Someone mentioned you".into(),
            untitled_page: "Untitled".into(),
            note_private_body: "Open {page}".into(),
            channel_name: "Messages and mentions".into(),
            channel_description: "Mentions and direct messages".into(),
        }
    }

    fn notice(
        item: &str,
        conversation: &str,
        author: Option<&str>,
        channel: Option<&str>,
    ) -> ChatPersonalNotice {
        ChatPersonalNotice {
            item_id: item.into(),
            conversation_id: conversation.into(),
            kind: if channel.is_some() {
                ChatPersonalNoticeKind::Mention
            } else {
                ChatPersonalNoticeKind::Direct
            },
            project_id: Some("project".into()),
            project_name: Some("Garden".into()),
            project_picture: None,
            channel_id: channel.map(|_| "channel".into()),
            channel_name: channel.map(str::to_owned),
            reply_thread_id: None,
            author_name: author.map(str::to_owned),
            author_key: None,
            preview: format!("text of {item}"),
            created_at: "2026-12-16T10:00:00.000Z".into(),
            unread_count: 1,
        }
    }

    fn note(id: &str, author: Option<&str>) -> NoteCandidate {
        NoteCandidate {
            id: id.into(),
            author_name: author.map(str::to_owned),
            page_title: String::new(),
            project_name: None,
            text: format!("text of {id}"),
        }
    }

    fn candidates(chat: Vec<ChatPersonalNotice>, notes: Vec<NoteCandidate>) -> Candidates {
        Candidates {
            chat,
            chat_enabled: true,
            chat_content: false,
            notes,
            notes_enabled: true,
            notes_content: false,
        }
    }

    fn store(keys: &[&str]) -> Option<AnnouncedStore> {
        Some(AnnouncedStore {
            version: ANNOUNCED_VERSION,
            vault_id: "vault".into(),
            keys: keys.iter().map(|key| (*key).to_owned()).collect(),
        })
    }

    fn run(
        candidates: &Candidates,
        previous: Option<AnnouncedStore>,
        delivery: Delivery,
    ) -> (PhoneNotices, AnnouncedStore) {
        plan(candidates, Some(&labels()), previous, "vault", delivery)
    }

    #[test]
    fn render_replaces_placeholders_once_and_keeps_unknown_braces() {
        assert_eq!(
            render(
                "{author} in #{channel} {other}",
                &[("author", "{channel}"), ("channel", "general")]
            ),
            "{channel} in #general {other}"
        );
        assert_eq!(render("{unclosed", &[("unclosed", "x")]), "{unclosed");
    }

    #[test]
    fn the_first_pass_or_another_vault_is_a_silent_baseline() {
        let input = candidates(
            vec![notice("m1", "c1", Some("Alice"), None)],
            vec![note("n1", None)],
        );
        let (notices, saved) = run(&input, None, Delivery::Announce);
        assert!(notices.items.is_empty());
        assert_eq!(saved.keys, ["message:m1", "note:n1"]);
        let other = Some(AnnouncedStore {
            vault_id: "other".into(),
            ..store(&[]).unwrap()
        });
        assert!(run(&input, other, Delivery::Announce).0.items.is_empty());
    }

    #[test]
    fn a_new_message_is_posted_once_per_conversation_counting_its_unread_notices() {
        let input = candidates(
            vec![
                notice("m3", "c1", Some("Alice"), None),
                notice("m2", "c1", Some("Alice"), None),
                notice("m1", "c2", Some("Bob"), Some("general")),
            ],
            vec![],
        );
        let (notices, saved) = run(
            &input,
            store(&["message:m2", "message:m1"]),
            Delivery::Announce,
        );
        assert_eq!(
            notices.items,
            [PhoneNotice {
                tag: "ganbaru-notice:chat:c1".into(),
                title: "Alice sent you 2 messages".into(),
                body: "Open Chat to read the message".into(),
                sub_text: Some("Garden".into()),
            }]
        );
        assert_eq!(
            notices.current_tags,
            ["ganbaru-notice:chat:c1", "ganbaru-notice:chat:c2"]
        );
        assert_eq!(saved.keys, ["message:m3", "message:m2", "message:m1"]);
        assert!(
            run(&input, Some(saved), Delivery::Announce)
                .0
                .items
                .is_empty()
        );
    }

    #[test]
    fn titles_follow_the_count_and_the_authors() {
        let one = candidates(
            vec![notice("m1", "c1", Some("Bob"), Some("general"))],
            vec![],
        );
        assert_eq!(
            run(&one, store(&[]), Delivery::Announce).0.items[0].title,
            "Bob mentioned you in #general"
        );
        let many = candidates(
            vec![
                notice("m2", "c1", None, Some("general")),
                notice("m1", "c1", Some("Bob"), Some("general")),
            ],
            vec![],
        );
        assert_eq!(
            run(&many, store(&[]), Delivery::Announce).0.items[0].title,
            "2 mentions in #general"
        );
        let mut busy = notice("m3", "c2", Some("Bob"), None);
        busy.unread_count = 70;
        assert_eq!(
            run(
                &candidates(vec![busy], vec![]),
                store(&[]),
                Delivery::Announce
            )
            .0
            .items[0]
                .title,
            "70 new messages"
        );
        let direct = candidates(vec![notice("m1", "c1", None, None)], vec![]);
        assert_eq!(
            run(&direct, store(&[]), Delivery::Announce).0.items[0].title,
            "Unknown member wrote to you"
        );
    }

    #[test]
    fn content_shows_only_when_allowed() {
        let mut input = candidates(
            vec![notice("m1", "c1", Some("Alice"), None)],
            vec![note("n1", Some("Bob"))],
        );
        let (notices, _) = run(&input, store(&[]), Delivery::Announce);
        assert_eq!(notices.items[0].body, "Open Chat to read the message");
        assert_eq!(notices.items[1].title, "Bob mentioned you");
        assert_eq!(notices.items[1].body, "Open Untitled");
        input.chat_content = true;
        input.notes_content = true;
        let (notices, _) = run(&input, store(&[]), Delivery::Announce);
        assert_eq!(notices.items[0].body, "text of m1");
        assert_eq!(notices.items[1].body, "text of n1");
    }

    #[test]
    fn quiet_holds_new_rows_until_a_later_pass() {
        let input = candidates(
            vec![notice("m1", "c1", Some("Alice"), None)],
            vec![note("n1", None)],
        );
        let (notices, saved) = run(&input, store(&[]), Delivery::Hold);
        assert!(notices.items.is_empty());
        assert!(saved.keys.is_empty());
        assert_eq!(
            run(&input, Some(saved), Delivery::Announce).0.items.len(),
            2
        );
    }

    #[test]
    fn a_switched_off_source_or_the_foreground_marks_rows_without_posting() {
        let mut input = candidates(
            vec![notice("m1", "c1", Some("Alice"), None)],
            vec![note("n1", None)],
        );
        input.chat_enabled = false;
        let (notices, saved) = run(&input, store(&[]), Delivery::Announce);
        assert_eq!(notices.items.len(), 1);
        assert_eq!(notices.items[0].tag, "ganbaru-notice:note:n1");
        assert_eq!(saved.keys, ["message:m1", "note:n1"]);
        let (notices, saved) = run(
            &candidates(input.chat, input.notes),
            store(&[]),
            Delivery::MarkSeen,
        );
        assert!(notices.items.is_empty());
        assert_eq!(saved.keys.len(), 2);
    }

    #[test]
    fn without_labels_nothing_is_posted_but_rows_are_announced() {
        let input = candidates(vec![notice("m1", "c1", Some("Alice"), None)], vec![]);
        let (notices, saved) = plan(&input, None, store(&[]), "vault", Delivery::Announce);
        assert!(notices.items.is_empty());
        assert_eq!(saved.keys, ["message:m1"]);
    }

    #[test]
    fn the_store_keeps_current_keys_first_and_stays_bounded() {
        let old: Vec<String> = (0..MAX_ANNOUNCED_KEYS)
            .map(|index| format!("message:old{index}"))
            .collect();
        let previous = Some(AnnouncedStore {
            version: ANNOUNCED_VERSION,
            vault_id: "vault".into(),
            keys: old,
        });
        let input = candidates(vec![notice("m1", "c1", Some("Alice"), None)], vec![]);
        let (_, saved) = run(&input, previous, Delivery::Announce);
        assert_eq!(saved.keys.len(), MAX_ANNOUNCED_KEYS);
        assert_eq!(saved.keys[0], "message:m1");
        assert_eq!(saved.keys[1], "message:old0");
    }

    #[test]
    fn labels_are_validated_and_round_trip_through_the_config_directory() {
        let directory =
            std::env::temp_dir().join(format!("ganbaru-phone-labels-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        assert_eq!(read_labels(&directory), None);
        save_labels(&directory, &labels()).unwrap();
        assert_eq!(read_labels(&directory), Some(labels()));
        let mut empty = labels();
        empty.channel_name = " ".into();
        assert!(save_labels(&directory, &empty).is_err());
        let mut long = labels();
        long.message_body = "x".repeat(MAX_LABEL_CHARS + 1);
        assert!(save_labels(&directory, &long).is_err());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn long_text_is_clipped() {
        let long = "word ".repeat(100);
        let clipped = clip(&long, MAX_BODY_CHARS);
        assert!(clipped.chars().count() <= MAX_BODY_CHARS + 1);
        assert!(clipped.ends_with('…'));
    }
}
