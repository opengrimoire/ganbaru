//! What UI Automation tells about the element with the focus means, without any call to Windows.

use crate::focus::{Focus, MAX_BEFORE, Place, last_characters};
use std::time::Duration;

/// How long an app may take to show the characters it was sent.
const SETTLE_TIME: Duration = Duration::from_millis(400);

/// The kind of control that has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// A text field.
    Edit,
    /// The content of a window, such as a page or a letter.
    Document,
    /// A cell of a table.
    Cell,
    Other,
}

/// What the app of the focused element tells about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    pub control: Control,
    /// `None` when the app did not answer.
    pub password: Option<bool>,
    /// Whether the value of the element is read-only, when it has one.
    pub value_read_only: Option<bool>,
    /// Whether the text at the caret is read-only, when the app tells it.
    pub caret_read_only: Option<bool>,
    /// Whether the element has readable text.
    pub has_text: bool,
    /// Whether the window with the focus shows a system caret.
    pub has_caret: bool,
}

/// Whether words can be written into the element.
///
/// Apps answer these questions very differently. A page that is only read is a document with a
/// read-only value, a list of choices has a value that can change but holds no text, and a terminal
/// or a word processor tells about its text but has no value.
pub fn place_of(evidence: Evidence) -> Place {
    match evidence.password {
        Some(true) => return Place::Secret,
        // An app that cannot say so could show a password.
        None => return Place::Nowhere,
        Some(false) => {}
    }
    let takes_keys = evidence.control != Control::Other || evidence.has_text || evidence.has_caret;
    let writable = match (evidence.value_read_only, evidence.caret_read_only) {
        (Some(read_only), _) | (None, Some(read_only)) => !read_only,
        // Only the system caret shows that a table without values is being edited.
        (None, None) => evidence.control != Control::Cell || evidence.has_caret,
    };
    if takes_keys && writable {
        Place::Text
    } else {
        Place::Nowhere
    }
}

/// Follows the caret through the answers of the apps.
#[derive(Debug, Default)]
pub struct Watch {
    visit: u64,
    place: Option<Place>,
    before: Option<String>,
    /// The end of the last word that was typed here.
    typed: Option<String>,
    /// The element refused the characters it was sent.
    refused: bool,
}

impl Watch {
    pub fn focus(&self) -> Focus {
        Focus {
            place: match self.place {
                Some(place) if !self.refused => place,
                _ => Place::Nowhere,
            },
            before: self.before.clone(),
            visit: self.visit,
        }
    }

    /// Takes a new answer. `same` tells whether the element is the one of the last answer, and
    /// `since_typed` how long ago characters were sent.
    pub fn see(
        &mut self,
        place: Place,
        before: Option<String>,
        same: bool,
        since_typed: Option<Duration>,
    ) {
        let settled = since_typed.is_none_or(|elapsed| elapsed >= SETTLE_TIME);
        // After a click elsewhere, a key, or a sent message, other text is before the caret.
        let moved = settled
            && match (&self.typed, &before) {
                (Some(typed), Some(before)) => !before.ends_with(typed.as_str()),
                _ => false,
            };
        if !same || moved {
            self.visit += 1;
            self.typed = None;
        }
        if !same {
            self.refused = false;
        }
        self.place = Some(place);
        self.before = before;
    }

    /// The element got `text`.
    pub fn typed(&mut self, text: &str) {
        if let Some(word) = text.split_whitespace().next_back() {
            let characters: Vec<char> = word.chars().collect();
            self.typed = Some(last_characters(&characters));
        }
    }

    /// The element took nothing, so it counts as no text until another one has the focus.
    pub fn refuse(&mut self) {
        self.refused = true;
    }
}

/// `text` as the end of the text before a caret.
pub fn before_caret(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    last_characters(&characters)
}

/// [`MAX_BEFORE`] for calls that count in signed numbers.
#[cfg_attr(not(windows), allow(dead_code))]
pub const MAX_BEFORE_UNITS: i32 = MAX_BEFORE as i32;

/// The UTF-16 units to type for `text`. A control character would act as a key, such as Enter,
/// which sends a message in many apps.
pub fn typed_units(text: &str) -> Vec<u16> {
    text.chars()
        .filter(|character| !character.is_control())
        .collect::<String>()
        .encode_utf16()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: Evidence = Evidence {
        control: Control::Edit,
        password: Some(false),
        value_read_only: Some(false),
        caret_read_only: None,
        has_text: true,
        has_caret: false,
    };
    const LATER: Option<Duration> = Some(Duration::from_secs(1));

    #[test]
    fn a_password_or_an_unknown_field_never_takes_words() {
        let password = Evidence {
            password: Some(true),
            ..FIELD
        };
        assert_eq!(place_of(password), Place::Secret);
        let unknown = Evidence {
            password: None,
            ..FIELD
        };
        assert_eq!(place_of(unknown), Place::Nowhere);
    }

    #[test]
    fn a_text_field_takes_words_unless_it_is_read_only() {
        assert_eq!(place_of(FIELD), Place::Text);
        let read_only = Evidence {
            value_read_only: Some(true),
            ..FIELD
        };
        assert_eq!(place_of(read_only), Place::Nowhere);
    }

    #[test]
    fn a_page_is_read_and_a_letter_is_written() {
        let page = Evidence {
            control: Control::Document,
            value_read_only: Some(true),
            ..FIELD
        };
        assert_eq!(place_of(page), Place::Nowhere);
        let letter = Evidence {
            control: Control::Document,
            value_read_only: None,
            caret_read_only: Some(false),
            ..FIELD
        };
        assert_eq!(place_of(letter), Place::Text);
        let protected = Evidence {
            caret_read_only: Some(true),
            ..letter
        };
        assert_eq!(place_of(protected), Place::Nowhere);
    }

    #[test]
    fn a_control_without_text_takes_no_words() {
        let button = Evidence {
            control: Control::Other,
            value_read_only: None,
            has_text: false,
            ..FIELD
        };
        assert_eq!(place_of(button), Place::Nowhere);
        let choices = Evidence {
            value_read_only: Some(false),
            ..button
        };
        assert_eq!(place_of(choices), Place::Nowhere);
    }

    #[test]
    fn a_terminal_a_cell_and_an_old_app_take_words() {
        let terminal = Evidence {
            control: Control::Other,
            value_read_only: None,
            ..FIELD
        };
        assert_eq!(place_of(terminal), Place::Text);
        let cell = Evidence {
            control: Control::Cell,
            has_text: false,
            ..FIELD
        };
        assert_eq!(place_of(cell), Place::Text);
        let old_app = Evidence {
            has_text: false,
            has_caret: true,
            ..terminal
        };
        assert_eq!(place_of(old_app), Place::Text);
    }

    #[test]
    fn a_list_without_values_takes_no_words() {
        let row = Evidence {
            control: Control::Cell,
            value_read_only: None,
            has_text: false,
            ..FIELD
        };
        assert_eq!(place_of(row), Place::Nowhere);
    }

    #[test]
    fn another_element_is_another_visit() {
        let mut watch = Watch::default();
        assert_eq!(watch.focus().place, Place::Nowhere);
        watch.see(Place::Text, Some("Hola".into()), false, None);
        let first = watch.focus();
        assert_eq!(first.place, Place::Text);
        assert_eq!(first.before.as_deref(), Some("Hola"));
        watch.see(Place::Text, Some("Hola".into()), true, None);
        assert_eq!(watch.focus().visit, first.visit);
        watch.see(Place::Text, None, false, None);
        assert_ne!(watch.focus().visit, first.visit);
    }

    #[test]
    fn a_caret_that_left_the_typed_words_is_another_visit() {
        let mut watch = Watch::default();
        watch.see(Place::Text, Some(String::new()), false, None);
        let visit = watch.focus().visit;
        watch.typed("Hola a todos");
        // The app has not shown the words yet.
        let soon = Some(Duration::from_millis(50));
        watch.see(Place::Text, Some(String::new()), true, soon);
        assert_eq!(watch.focus().visit, visit);
        watch.see(Place::Text, Some("Hola a todos".into()), true, LATER);
        assert_eq!(watch.focus().visit, visit);
        // The message was sent, which emptied the field.
        watch.see(Place::Text, Some(String::new()), true, LATER);
        assert_eq!(watch.focus().visit, visit + 1);
        watch.see(Place::Text, Some(String::new()), true, LATER);
        assert_eq!(watch.focus().visit, visit + 1);
    }

    #[test]
    fn an_app_that_hides_its_text_keeps_the_visit() {
        let mut watch = Watch::default();
        watch.see(Place::Text, None, false, None);
        let visit = watch.focus().visit;
        watch.typed("Hola");
        watch.see(Place::Text, None, true, LATER);
        assert_eq!(watch.focus().visit, visit);
    }

    #[test]
    fn a_refusing_element_is_no_text_until_the_focus_moves() {
        let mut watch = Watch::default();
        watch.see(Place::Text, None, false, None);
        watch.refuse();
        watch.see(Place::Text, None, true, LATER);
        assert_eq!(watch.focus().place, Place::Nowhere);
        watch.see(Place::Text, None, false, None);
        assert_eq!(watch.focus().place, Place::Text);
    }

    #[test]
    fn typed_text_holds_whole_characters_and_no_keys() {
        assert_eq!(
            typed_units("sí\r\n\t\u{1b}"),
            "sí".encode_utf16().collect::<Vec<_>>()
        );
        assert_eq!(typed_units("👋").len(), 2);
    }

    #[test]
    fn the_text_before_the_caret_has_a_limit() {
        assert_eq!(before_caret(&"á".repeat(200)), "á".repeat(MAX_BEFORE));
        assert_eq!(before_caret("Hola"), "Hola");
    }
}
