//! Where an opened desktop notification leads, with the checks that keep the open events to
//! identifiers the frontend could have sent.

use serde::{Deserialize, Serialize};

/// Longest identifier a Chat notification target may carry back to the frontend.
pub const MAX_CHAT_NOTIFICATION_ID_BYTES: usize = 256;
/// Longest action label a Chat notification shows.
pub const MAX_CHAT_NOTIFICATION_ACTION_CHARS: usize = 64;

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
    pub fn is_valid(&self) -> bool {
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

/// Whether `id` is a received invitation id: 32 lowercase hex digits.
pub fn is_invitation_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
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
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Invitations {
                invitation_id: Some(id),
            } => is_invitation_id(id),
            _ => true,
        }
    }
}

/// The longest notifications list row key a list notification carries back.
pub const MAX_LIST_ROW_KEY_BYTES: usize = 512;

/// Whether a row key is short printable text, so the open event carries back only keys the
/// frontend could have sent.
pub fn is_list_row_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_LIST_ROW_KEY_BYTES && !key.chars().any(char::is_control)
}

/// What `list-notification-open` carries: where to go, and the row the notification showed,
/// which opening it marks as read. A summary of several rows names none.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListNotificationOpen {
    pub target: ListNotificationTarget,
    pub row_key: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
