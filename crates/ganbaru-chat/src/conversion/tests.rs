use super::*;

#[test]
fn derived_keys_depend_on_every_key_column_and_its_order() {
    let key = channel_membership_key("conversation", "agent").unwrap();
    assert!(key.starts_with(CHANNEL_MEMBERSHIP_KEY_PREFIX));
    assert_ne!(
        key,
        channel_membership_key("agent", "conversation").unwrap()
    );
    let sol = line_agent_id("codex", "sol").unwrap();
    assert!(sol.starts_with(LINE_AGENT_KEY_PREFIX));
    assert_eq!(sol, line_agent_id("codex", "sol").unwrap());
    assert_ne!(sol, line_agent_id("codex", "astra").unwrap());
    assert_ne!(sol, line_agent_id("claude", "sol").unwrap());
    let pinned = catalog_agent_id("claude", "opus").unwrap();
    assert!(pinned.starts_with(CATALOG_AGENT_KEY_PREFIX));
    assert_ne!(pinned, line_agent_id("claude", "opus").unwrap());
    assert_ne!(pinned, catalog_agent_id("codex", "opus").unwrap());
    assert_ne!(
        membership_key("a", "b").unwrap(),
        channel_membership_key("a", "b").unwrap()
    );
    assert_ne!(
        conversation_cursor_key("a", "b").unwrap(),
        reply_cursor_key("a", "b").unwrap()
    );
    assert_ne!(
        membership_key("a", "b").unwrap(),
        conversation_cursor_key("a", "b").unwrap()
    );
}
