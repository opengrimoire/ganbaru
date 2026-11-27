use crate::bounds::MAX_ROW_KEY_BYTES;
use crate::{
    CREATOR_TAG_HEX_CHARS, CreatorKeyError, creator_key, creator_tag, key_commits_to,
    key_creator_tag,
};

const ALICE: &str = "person:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const BOB: &str = "person:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

#[test]
fn a_key_commits_to_the_person_it_was_minted_for_and_no_other() {
    let key = creator_key("comment", ALICE, "8a6e0804-2bd0-4672-b79d-d97027f9071a").unwrap();
    assert!(key_commits_to(key.as_str(), ALICE));
    assert!(!key_commits_to(key.as_str(), BOB));
    assert_eq!(
        key_creator_tag(key.as_str()),
        Some(creator_tag(ALICE).as_str())
    );
}

#[test]
fn the_key_names_its_prefix_tag_and_unique_part_in_order() {
    let key = creator_key("conversation-item", ALICE, "ab12").unwrap();
    assert_eq!(
        key.as_str(),
        format!("conversation-item:{}:ab12", creator_tag(ALICE))
    );
    assert_eq!(creator_tag(ALICE).len(), CREATOR_TAG_HEX_CHARS);
    assert_ne!(creator_tag(ALICE), creator_tag(BOB));
}

#[test]
fn keys_of_other_shapes_commit_to_no_one() {
    let tag = creator_tag(ALICE);
    for key in [
        "8a6e0804-2bd0-4672-b79d-d97027f9071a".to_string(),
        format!("conversation-item:{tag}"),
        format!("conversation-item:{tag}:"),
        format!(":{tag}:unique"),
        format!("Item:{tag}:unique"),
        format!("item:{}:unique", tag.to_uppercase()),
        format!("item:{}:unique", &tag[1..]),
        format!("item:{tag}unique"),
    ] {
        assert!(!key_commits_to(&key, ALICE), "{key}");
    }
}

#[test]
fn a_key_needs_a_valid_prefix_a_unique_part_and_room() {
    assert_eq!(creator_key("", ALICE, "x"), Err(CreatorKeyError::Prefix));
    assert_eq!(creator_key("a:b", ALICE, "x"), Err(CreatorKeyError::Prefix));
    assert_eq!(creator_key("item", ALICE, ""), Err(CreatorKeyError::Unique));
    assert_eq!(
        creator_key("item", ALICE, "a\0b"),
        Err(CreatorKeyError::Unique)
    );
    let long = "x".repeat(MAX_ROW_KEY_BYTES);
    assert_eq!(
        creator_key("item", ALICE, &long),
        Err(CreatorKeyError::Length)
    );
}
