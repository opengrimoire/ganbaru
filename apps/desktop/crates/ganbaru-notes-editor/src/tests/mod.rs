//! Tests of the model. The fixtures come from the TypeScript editor, see `fixtures`.

mod document;
mod rich_text;

use serde_json::{Value, json};

use crate::{Block, Document};

/// A stored block with the given payload.
fn stored(id: &str, parent: Option<&str>, kind: &str, payload: Value) -> Block {
    let parent = match parent {
        Some(id) => json!({ "type": "block_id", "block_id": id }),
        None => json!({ "type": "page_id", "page_id": "page" }),
    };
    let mut block = json!({
        "object": "block", "id": id, "parent": parent, "type": kind,
        "has_children": false, "in_trash": false, "edit_revision": "e3", "content_revision": "c2",
    });
    block[kind] = payload;
    Block::from_json(&block).expect("a valid block")
}

/// A text block.
fn text(id: &str, parent: Option<&str>, kind: &str, text: &str) -> Block {
    let rich_text = crate::RichText::plain(text).to_json();
    stored(
        id,
        parent,
        kind,
        json!({ "rich_text": rich_text, "color": "default" }),
    )
}

/// A document whose blocks know whether they have children.
fn document(blocks: Vec<Block>) -> Document {
    let parents: Vec<_> = blocks
        .iter()
        .filter_map(|b| b.parent.block().cloned())
        .collect();
    let blocks = blocks.into_iter().map(|mut block| {
        block.has_children |= parents.contains(&block.id);
        block
    });
    Document::new("page", blocks).expect("a valid page")
}
