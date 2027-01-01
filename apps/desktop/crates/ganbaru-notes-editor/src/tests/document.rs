use std::sync::Arc;

use serde_json::json;

use super::{document, stored, text};
use crate::{
    ApplyError, Block, BlockContent, BlockId, Change, Document, Edit, EditKind, Parent, Placement,
    Position, RichText, Selection,
};

fn ids(document: &Document) -> Vec<&str> {
    document.rows().iter().map(|row| row.id.as_str()).collect()
}

fn page() -> Document {
    let toggle = |open| json!({ "rich_text": [], "color": "default", "ganbaru_open": open });
    document(vec![
        text("a", None, "numbered_list_item", "First"),
        stored("open", None, "toggle", toggle(true)),
        text("inside", Some("open"), "numbered_list_item", "Child"),
        stored("closed", None, "toggle", toggle(false)),
        text("hidden", Some("closed"), "paragraph", "Hidden"),
        text("b", None, "paragraph", "Last"),
    ])
}

#[test]
fn rows_hide_the_children_of_closed_toggles() {
    let document = page();
    assert_eq!(ids(&document), ["a", "open", "inside", "closed", "b"]);
    let inside = &document.rows()[2];
    assert_eq!(
        (inside.depth, inside.level, inside.ordinal),
        (1, 1, Some(1))
    );
    assert_eq!(document.row_index(&"hidden".into()), None);
    assert!(document.is_inside(&"hidden".into(), &"closed".into()));
}

#[test]
fn a_selection_orders_over_the_page() {
    let document = page();
    let selection = Selection::new(Position::new("b".into(), 2), Position::new("a".into(), 1));
    let (start, end) = selection.ordered(&document).expect("visible");
    assert_eq!((start.block.as_str(), end.block.as_str()), ("a", "b"));
    assert_eq!(selection.range_in(&document, &"inside".into()), Some(0..5));
    assert_eq!(selection.range_in(&document, &"a".into()), Some(1..5));
    assert_eq!(
        document
            .next_grapheme(&Position::new("a".into(), 5))
            .block
            .as_str(),
        "open"
    );
    let back = document.previous_grapheme(&Position::new("b".into(), 0));
    assert_eq!(back, Position::new("closed".into(), 0));
}

fn edit(changes: Vec<Change>) -> Edit {
    Edit {
        kind: EditKind::Text,
        changes,
        selection_before: None,
        selection_after: None,
    }
}

fn assert_same(left: &Document, right: &Document) {
    assert_eq!(left.rows(), right.rows());
    assert_eq!(left.len(), right.len());
    for row in left.rows() {
        assert_eq!(left.block(&row.id), right.block(&row.id));
        assert_eq!(left.children(&row.id), right.children(&row.id));
    }
}

#[test]
fn an_edit_and_its_inverse_are_exact() {
    let before = page();
    let mut document = before.clone();
    let a = BlockId::from("a");
    let content = Arc::clone(document.content(&a).expect("block"));
    let after = Arc::new(content.with_text(RichText::plain("Changed")));
    let new = Block::new(
        "new".into(),
        Parent::Block(a.clone()),
        BlockContent::empty_paragraph(),
    );
    let b = BlockId::from("b");
    let edit = edit(vec![
        Change::Update {
            id: a.clone(),
            before: content,
            after,
        },
        Change::Insert {
            block: Arc::new(new),
            at: Placement {
                parent: Parent::Block(a.clone()),
                after: None,
            },
        },
        Change::Move {
            id: "closed".into(),
            from: document.placement(&"closed".into()).expect("block"),
            to: Placement {
                parent: Parent::Page,
                after: None,
            },
        },
        Change::Remove {
            block: Arc::clone(document.block(&b).expect("block")),
            at: Placement {
                parent: Parent::Page,
                after: Some("open".into()),
            },
        },
    ]);
    document.apply(&edit).expect("fits");
    assert_eq!(ids(&document), ["closed", "a", "new", "open", "inside"]);
    assert!(document.block(&a).expect("block").has_children);
    assert!(document.generation() > before.generation());
    document.apply(&edit.inverse()).expect("fits");
    assert_same(&document, &before);
}

#[test]
fn a_failed_edit_changes_nothing() {
    let before = page();
    let mut document = before.clone();
    let open = BlockId::from("open");
    let edit = edit(vec![
        Change::Move {
            id: "b".into(),
            from: document.placement(&"b".into()).expect("block"),
            to: Placement {
                parent: Parent::Page,
                after: None,
            },
        },
        Change::Move {
            id: open.clone(),
            from: Placement {
                parent: Parent::Page,
                after: Some("a".into()),
            },
            to: Placement {
                parent: Parent::Block("inside".into()),
                after: None,
            },
        },
    ]);
    assert_eq!(
        document.apply(&edit),
        Err(ApplyError::InvalidPlacement(open))
    );
    assert_same(&document, &before);
    assert_eq!(document.generation(), before.generation());
}

#[test]
fn children_can_load_later() {
    let mut parent = text("p", None, "paragraph", "Parent");
    parent.has_children = true;
    let mut document = Document::new("page", [parent]).expect("valid");
    assert!(!document.has_loaded_children(&"p".into()));
    let child = text("c", Some("p"), "paragraph", "Child");
    document
        .load_children(&"p".into(), vec![child])
        .expect("fits");
    assert!(document.has_loaded_children(&"p".into()));
    assert_eq!(ids(&document), ["p", "c"]);
}

#[test]
fn a_block_keeps_every_stored_field() {
    let block = json!({
        "object": "block", "id": "t", "parent": { "type": "page_id", "page_id": "page" },
        "type": "table", "table": { "table_width": 2, "deep": { "x": [null] } },
        "has_children": true, "in_trash": false, "archived": false, "edit_revision": "e3",
        "created_time": "2026-01-01T00:00:00.000Z", "future": 1,
    });
    assert_eq!(
        Block::from_json(&block).expect("valid").to_json("page"),
        block
    );
}
