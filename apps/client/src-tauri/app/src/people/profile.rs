//! The profile fields this person shares on a contact card, read from the vault preferences.

use super::ContactsError;
use ganbaru_contacts::{MAX_DISPLAY_NAME_BYTES, is_disallowed_display_character};
use ganbaru_sync::domains::collaboration::MAX_MEMBER_FULL_NAME_CHARS;
use tauri::{AppHandle, Runtime};

const PROFILE_KEY: &str = "profile";
const DISPLAY_NAME_KEY: &str = "displayName";
const FULL_NAME_KEY: &str = "fullName";
const COLOR_KEY: &str = "color";
const DEFAULT_COLOR: u8 = 30;
const MAX_COLOR: u8 = 31;

/// The profile fields a card carries.
pub(crate) struct CardProfile {
    pub display_name: String,
    pub color: u8,
    /// The full name the person shares with contacts and the members of their shared spaces,
    /// empty when they set none.
    pub full_name: String,
}

/// Reads the profile display name and color from the vault preference view.
pub(crate) async fn read_profile<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<CardProfile, ContactsError> {
    let view = crate::vault::preferences::effective_view(app).await?;
    profile_from_view(&view)
}

/// The card profile of a preference view, refused when the display name is missing.
fn profile_from_view(view: &serde_json::Value) -> Result<CardProfile, ContactsError> {
    let profile = view.get(PROFILE_KEY);
    let display_name = profile
        .and_then(|profile| profile.get(DISPLAY_NAME_KEY))
        .and_then(serde_json::Value::as_str)
        .map(shareable_display_name)
        .filter(|name| !name.is_empty())
        .map(|name| truncate_at_char_boundary(&name, MAX_DISPLAY_NAME_BYTES))
        .ok_or_else(|| {
            ContactsError::ProfileIncomplete("set a display name in the profile first".to_string())
        })?;
    let color = profile
        .and_then(|profile| profile.get(COLOR_KEY))
        .and_then(serde_json::Value::as_u64)
        .and_then(|color| u8::try_from(color).ok())
        .filter(|color| *color <= MAX_COLOR)
        .unwrap_or(DEFAULT_COLOR);
    let full_name = profile
        .and_then(|profile| profile.get(FULL_NAME_KEY))
        .and_then(serde_json::Value::as_str)
        .map(shareable_full_name)
        .unwrap_or_default();
    Ok(CardProfile {
        display_name,
        color,
        full_name,
    })
}

/// The shareable form of the profile full name, cut to the bound every reader accepts.
fn shareable_full_name(name: &str) -> String {
    let cut: String = shareable_display_name(name)
        .chars()
        .take(MAX_MEMBER_FULL_NAME_CHARS)
        .collect();
    cut.trim_end().to_string()
}

/// The profile name without characters every card decoder refuses. Profile settings reject them
/// on entry, so this only matters for a name written some other way, which still gets a card.
fn shareable_display_name(name: &str) -> String {
    name.chars()
        .filter(|character| !is_disallowed_display_character(*character))
        .collect::<String>()
        .trim()
        .to_string()
}

fn truncate_at_char_boundary(value: &str, max_bytes: usize) -> String {
    let mut end = value.len().min(max_bytes);
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_drop_characters_card_decoders_refuse_and_keep_joiners() {
        assert_eq!(shareable_display_name(" Ana\u{202E}lia\u{200B} "), "Analia");
        assert_eq!(shareable_display_name("\u{2066}\u{2069}"), "");
        assert_eq!(shareable_display_name("👩\u{200D}💻"), "👩\u{200D}💻");
        assert_eq!(shareable_display_name("می\u{200C}خواهم"), "می\u{200C}خواهم");
    }

    #[test]
    fn the_card_profile_shares_the_full_name_cut_to_the_member_bound() {
        let profile = profile_from_view(&serde_json::json!({
            "profile": { "displayName": "Ada", "fullName": " Ada\u{202E} Lovelace " },
        }))
        .unwrap();
        assert_eq!(profile.full_name, "Ada Lovelace");

        let long = format!("{} tail", "é".repeat(MAX_MEMBER_FULL_NAME_CHARS - 1));
        let profile = profile_from_view(&serde_json::json!({
            "profile": { "displayName": "Ada", "fullName": long },
        }))
        .unwrap();
        assert_eq!(
            profile.full_name.chars().count(),
            MAX_MEMBER_FULL_NAME_CHARS - 1
        );
        assert!(profile.full_name.len() <= ganbaru_contacts::MAX_FULL_NAME_BYTES);
    }

    #[test]
    fn preferences_card_profile_reads_the_view_and_defaults_the_color() {
        let profile = profile_from_view(&serde_json::json!({
            "profile": { "displayName": " Ada ", "color": 7 },
        }))
        .unwrap();
        assert_eq!((profile.display_name.as_str(), profile.color), ("Ada", 7));

        let profile =
            profile_from_view(&serde_json::json!({ "profile": { "displayName": "Ada" } })).unwrap();
        assert_eq!(profile.color, DEFAULT_COLOR);
        assert_eq!(profile.full_name, "");

        for view in [
            serde_json::json!({}),
            serde_json::json!({ "profile": { "displayName": "\u{2066}" } }),
        ] {
            assert!(matches!(
                profile_from_view(&view),
                Err(ContactsError::ProfileIncomplete(_))
            ));
        }
    }
}
