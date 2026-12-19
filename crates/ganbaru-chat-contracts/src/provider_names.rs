//! Display names of the provider families, shared by the provider registry and by builds that
//! carry no provider runtime, such as Android, which still label agents shared with others.
//!
//! Family display names are the CLI product each family runs, not the company behind its models:
//! a family is the program Ganbaru drives, and the model picker groups models by company on its
//! own.

/// Display name of the `codex` family.
pub const CODEX_DISPLAY_NAME: &str = "Codex CLI";
/// Display name of the `claude` family.
pub const CLAUDE_DISPLAY_NAME: &str = "Claude Code";
/// Display name of the `cursor` family.
pub const CURSOR_DISPLAY_NAME: &str = "Cursor CLI";
/// Display name of the `grok` family.
pub const GROK_DISPLAY_NAME: &str = "Grok Build";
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
