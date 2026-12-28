//! The bounded merge a held edit runs: what merges, what needs a choice, and the size bound.

use serde_json::{Value, json};

use super::*;

fn text(content: &str) -> String {
    json!({ "rich_text": [{
        "type": "text",
        "text": { "content": content, "link": null },
        "annotations": {
            "bold": false, "italic": false, "strikethrough": false,
            "underline": false, "code": false, "color": "default",
        },
        "plain_text": content,
        "href": null,
    }] })
    .to_string()
}

async fn merge(base: &str, left: &str, right: &str) -> Option<Value> {
    merge_bounded_block_text(base.to_owned(), left.to_owned(), right.to_owned())
        .await
        .expect("the merge runs")
        .map(|merged| serde_json::from_str(&merged).expect("merged JSON"))
}

#[tokio::test]
async fn edits_to_different_words_merge() {
    let merged = merge(
        &text("one two three"),
        &text("1 two three"),
        &text("one two 3"),
    )
    .await;
    let expected: Value = serde_json::from_str(&text("1 two 3")).expect("expected JSON");
    assert_eq!(merged, Some(expected));
}

#[tokio::test]
async fn edits_that_need_a_choice_return_none() {
    assert_eq!(
        merge(&text("one"), &text("mine"), &text("theirs")).await,
        None
    );
    assert_eq!(
        merge("not json", &text("mine"), &text("theirs")).await,
        None
    );
}

#[tokio::test]
async fn an_input_above_the_block_bound_returns_none_in_every_position() {
    let large = text(&"a".repeat(MAX_BLOCK_TEXT_BYTES));
    let small = text("one");
    assert_eq!(merge(&large, &small, &small).await, None);
    assert_eq!(merge(&small, &large, &small).await, None);
    assert_eq!(merge(&small, &small, &large).await, None);
}
