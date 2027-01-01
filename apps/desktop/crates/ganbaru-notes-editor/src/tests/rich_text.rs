use serde_json::json;

use crate::{RichText, Style, StylePatch, Toggle};

fn mention(label: &str) -> serde_json::Value {
    json!({
        "type": "mention", "mention": { "type": "page", "page": { "id": "p" } },
        "annotations": { "bold": true }, "plain_text": label, "href": null, "extra": [1],
    })
}

#[test]
fn keeps_unknown_fields_and_changes_only_what_an_edit_changed() {
    let stored = json!([
        { "type": "text", "text": { "content": "ab", "link": null, "x": 1 }, "plain_text": "ab",
          "annotations": { "bold": true, "color": "future" }, "href": null, "y": 2 },
        mention("@Page"), { "type": "later", "value": 1 },
    ]);
    let rich_text = RichText::from_json(&stored).expect("valid");
    assert_eq!(rich_text.text(), "ab@Page");
    assert_eq!(rich_text.to_json(), stored);

    let italic = rich_text
        .with_style(0..1, &StylePatch::set(Toggle::Italic, true))
        .to_json();
    assert_eq!(
        italic[0]["text"],
        json!({ "content": "a", "link": null, "x": 1 })
    );
    assert_eq!(
        italic[0]["annotations"],
        json!({ "bold": true, "color": "future", "italic": true })
    );
    assert_eq!(italic[1]["plain_text"], "b");
    assert_eq!(italic[1]["y"], 2);
    assert_eq!(italic[2], mention("@Page"));
}

#[test]
fn an_edit_never_splits_an_inline_object() {
    let rich_text = RichText::from_json(&json!([mention("@Page")])).expect("valid");
    let typed = rich_text.replace(3..3, &RichText::plain("x"));
    assert_eq!(typed.text(), "@Pagex");
    assert_eq!(rich_text.replace(1..2, &RichText::plain("x")).text(), "x");
    assert_eq!(rich_text.next_grapheme(0), Some(5));
    assert_eq!(rich_text.previous_grapheme(5), Some(0));
}

#[test]
fn an_object_without_a_label_survives_edits_beside_it() {
    let stored = json!([mention("")]);
    let rich_text = RichText::from_json(&stored).expect("valid");
    assert!(!rich_text.is_empty());
    let typed = rich_text.replace(0..0, &RichText::plain("x"));
    assert_eq!(typed.to_json()[0], mention(""));
    assert_eq!(typed.replace(0..1, &RichText::plain("")).to_json(), stored);
    assert_eq!(rich_text.with_plain_text("x").to_json()[0], mention(""));
    let shown = RichText::from_json_with_labels(&stored, |_| Some("Plan".to_owned()));
    let shown = shown.expect("valid");
    assert_eq!(shown.text(), "Plan");
    assert_eq!(shown.to_json(), stored);
}

#[test]
fn equal_neighbors_merge() {
    let bold = Style {
        bold: true,
        ..Style::default()
    };
    let text = RichText::styled("one", bold.clone()).concat(&RichText::styled(" two", bold));
    assert_eq!(text.spans().len(), 1);
    assert_eq!(text.text(), "one two");
}

#[test]
fn caret_stops_follow_graphemes_and_words() {
    let family = "👩‍👩‍👧";
    let text = RichText::plain(format!("e\u{301}{family}漢 שלום"));
    assert_eq!(text.next_grapheme(0), Some(3));
    assert_eq!(text.next_grapheme(3), Some(3 + family.len()));
    assert_eq!(text.previous_grapheme(3 + family.len()), Some(3));
    assert_eq!(text.previous_grapheme(0), None);
    assert_eq!(text.next_grapheme(text.len()), None);
    let words = RichText::plain("one, two");
    assert_eq!(words.next_word(0), 3);
    assert_eq!(words.next_word(3), 8);
    assert_eq!(words.previous_word(8), 5);
    assert_eq!(words.previous_word(5), 0);
    assert_eq!(words.word_at(6), 5..8);
}
