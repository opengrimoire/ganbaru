//! Display names of the provider families, shared by the provider registry and by builds that
//! carry no provider runtime, such as Android, which still label agents shared with others.
//!
//! A family is named by the company behind its program, never by the program itself: `claude` is
//! Anthropic, not its CLI product. OpenCode and Cursor share their name with the company, and the
//! generic `acp` family has none.

/// Display name of the `codex` family.
pub const CODEX_DISPLAY_NAME: &str = "OpenAI";
/// Display name of the `claude` family.
pub const CLAUDE_DISPLAY_NAME: &str = "Anthropic";
/// Display name of the `cursor` family.
pub const CURSOR_DISPLAY_NAME: &str = "Cursor";
/// Display name of the `grok` family.
pub const GROK_DISPLAY_NAME: &str = "xAI";
/// Display name of the `opencode` family.
pub const OPENCODE_DISPLAY_NAME: &str = "OpenCode";
/// Display name of the generic `acp` family.
pub const ACP_DISPLAY_NAME: &str = "ACP agent";

/// The display name of a known provider family, or `None` for a family this build does not know.
#[must_use]
pub fn provider_family_display_name(family_id: &str) -> Option<&'static str> {
    match family_id {
        "codex" => Some(CODEX_DISPLAY_NAME),
        "claude" => Some(CLAUDE_DISPLAY_NAME),
        "cursor" => Some(CURSOR_DISPLAY_NAME),
        "grok" => Some(GROK_DISPLAY_NAME),
        "opencode" => Some(OPENCODE_DISPLAY_NAME),
        "acp" => Some(ACP_DISPLAY_NAME),
        _ => None,
    }
}
