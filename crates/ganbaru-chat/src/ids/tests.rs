use super::*;
use ganbaru_sync_contracts::bounds::MAX_ROW_KEY_BYTES;
use std::collections::BTreeSet;

#[test]
fn new_id_is_prefix_and_32_lowercase_hex_digits() {
    let id = new_id("conversation-item").expect("random id");
    let (prefix, digits) = id.split_once(':').expect("separator");

    assert_eq!(prefix, "conversation-item");
    assert_eq!(digits.len(), 32);
    assert!(
        digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
    assert!(id.len() <= MAX_ROW_KEY_BYTES);
}

#[test]
fn a_new_agent_id_is_a_named_agent_key_sync_lets_a_person_delete() {
    let id = new_id("agent").expect("random id");
    assert!(
        ganbaru_sync_contracts::chat_agents::is_named_agent_key(&id),
        "{id}"
    );
}

#[test]
fn new_id_does_not_repeat() {
    let ids: BTreeSet<String> = (0..256)
        .map(|_| new_id("message-revision").expect("random id"))
        .collect();

    assert_eq!(ids.len(), 256);
}

#[test]
fn derived_id_equals_derived_key_for_the_same_parts() {
    let parts = ["conversation-item:00112233445566778899aabbccddeeff"];
    let expected = derived_key(REPLY_THREAD_ID_PREFIX, &parts)
        .expect("derived key")
        .into_string();

    assert_eq!(
        derived_id(REPLY_THREAD_ID_PREFIX, &parts).expect("derived id"),
        expected
    );
    assert_eq!(
        derived_id(REPLY_THREAD_ID_PREFIX, &parts).expect("derived id"),
        derived_id(REPLY_THREAD_ID_PREFIX, &parts).expect("derived id")
    );
    assert_ne!(
        derived_id(ASSIGNMENT_INPUT_ID_PREFIX, &parts).expect("derived id"),
        expected
    );
}

#[test]
fn derived_id_rejects_invalid_inputs() {
    assert!(derived_id("Reply Thread", &["root"]).is_err());
    assert!(derived_id(REPLY_THREAD_ID_PREFIX, &[]).is_err());
    assert!(derived_id(REPLY_THREAD_ID_PREFIX, &["root\0item"]).is_err());
}

const ALICE: &str = "person:alice";
const BOB: &str = "person:bob";

#[test]
fn a_creator_id_commits_to_its_creator_and_no_one_else() {
    let random = new_creator_id(CONVERSATION_ITEM_ID_PREFIX, ALICE).expect("creator id");
    let derived =
        derived_creator_id(MESSAGE_REVISION_ID_PREFIX, ALICE, &["part"]).expect("creator id");

    for id in [&random, &derived] {
        assert!(ganbaru_sync_contracts::key_commits_to(id, ALICE), "{id}");
        assert!(!ganbaru_sync_contracts::key_commits_to(id, BOB), "{id}");
        assert!(id.len() <= MAX_ROW_KEY_BYTES);
    }
    assert!(random.starts_with("conversation-item:"));
    assert!(derived.starts_with("message-revision:"));
}

#[test]
fn a_derived_creator_id_repeats_for_its_creator_and_differs_for_another() {
    let parts = ["scheduled", "scheduled-message:1"];
    let alice = derived_creator_id(CONVERSATION_ITEM_ID_PREFIX, ALICE, &parts).expect("id");

    assert_eq!(
        derived_creator_id(CONVERSATION_ITEM_ID_PREFIX, ALICE, &parts).expect("id"),
        alice
    );
    assert_ne!(
        derived_creator_id(CONVERSATION_ITEM_ID_PREFIX, BOB, &parts).expect("id"),
        alice
    );
}

#[test]
fn a_derived_creator_id_pattern_matches_the_id_of_every_creator_only() {
    let parts = ["outcome", "work-assignment:child"];
    let pattern = derived_creator_id_pattern(CONVERSATION_ITEM_ID_PREFIX, &parts).expect("pattern");
    let (head, tail) = pattern.split_once('%').expect("one wildcard");
    for person in [ALICE, BOB] {
        let id = derived_creator_id(CONVERSATION_ITEM_ID_PREFIX, person, &parts).expect("id");
        assert!(id.starts_with(head) && id.ends_with(tail), "{id} {pattern}");
    }
    let other =
        derived_creator_id(CONVERSATION_ITEM_ID_PREFIX, ALICE, &["outcome", "other"]).expect("id");
    assert!(!other.ends_with(tail));
    assert!(!pattern.contains('_'));
    assert!(derived_creator_id_pattern("message_reference", &parts).is_err());
}

#[test]
fn a_creator_bound_id_keeps_an_id_of_its_creator_and_rebinds_any_other() {
    let requested = "channel:4b2a7c1e-9d3f-4e5a-8b6c-1f2e3d4c5b6a";
    let bound = creator_bound_id("channel", ALICE, requested).expect("bound id");

    assert!(ganbaru_sync_contracts::key_commits_to(&bound, ALICE));
    assert!(bound.starts_with("channel:"));
    assert!(bound.ends_with(":4b2a7c1e-9d3f-4e5a-8b6c-1f2e3d4c5b6a"));
    assert!(bound.len() <= MAX_ROW_KEY_BYTES);
    assert_eq!(
        creator_bound_id("channel", ALICE, &bound).expect("kept id"),
        bound
    );

    let rebound = creator_bound_id("channel", BOB, &bound).expect("rebound id");
    assert!(ganbaru_sync_contracts::key_commits_to(&rebound, BOB));
    assert!(!ganbaru_sync_contracts::key_commits_to(&rebound, ALICE));
}
