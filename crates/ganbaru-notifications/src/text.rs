//! Bounds and escaping of the text a desktop notification shows.

/// Longest summary shown, in characters.
pub const MAX_NOTIFICATION_SUMMARY_CHARS: usize = 160;
/// Longest body shown, in characters, before escaping.
pub const MAX_NOTIFICATION_BODY_CHARS: usize = 1_000;
/// Longest distraction app or limit name shown, in characters.
pub const MAX_DISTRACTION_NAME_CHARS: usize = 80;
/// Ends text that was cut.
pub const NOTIFICATION_TRUNCATION_MARK: char = '\u{2026}';

/// Whether the notification server may render body markup: the freedesktop servers notify-rust
/// talks to on Linux and the BSDs. Windows shows text as given.
pub const BODY_MARKUP: bool = cfg!(all(unix, not(target_os = "macos")));

/// Escapes the characters that start markup.
pub fn escape_notification_markup(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Shortens `value` to at most `max_chars` characters, marking any cut with an ellipsis.
pub fn bounded_notification_text(value: &str, max_chars: usize) -> String {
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
pub fn notification_summary(value: &str, fallback: &str) -> String {
    let summary = value.lines().next().unwrap_or("").trim();
    if summary.is_empty() {
        fallback.to_string()
    } else {
        bounded_notification_text(summary, MAX_NOTIFICATION_SUMMARY_CHARS)
    }
}

/// `value` bounded before it is escaped, so no entity is split, and escaped where the server
/// may render body markup, so text never becomes a link, image, or style.
pub fn notification_body(value: &str) -> String {
    let bounded = bounded_notification_text(value, MAX_NOTIFICATION_BODY_CHARS);
    if BODY_MARKUP {
        escape_notification_markup(&bounded)
    } else {
        bounded
    }
}

/// First line of a distraction app or limit name, bounded, or `fallback` when it is blank.
pub fn distraction_notification_name(value: &str, fallback: &str) -> String {
    let name = value.lines().next().unwrap_or("").trim();
    if name.is_empty() {
        fallback.to_string()
    } else {
        bounded_notification_text(name, MAX_DISTRACTION_NAME_CHARS)
    }
}

#[cfg(test)]
mod tests {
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
}
