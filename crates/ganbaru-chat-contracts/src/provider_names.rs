//! Display names of the provider families, shared by the provider registry and by builds that
//! carry no provider runtime, such as Android, which still label agents shared with others.
//!
//! A family is named by the company behind its program, never by the program itself: `claude` is
//! Anthropic, not its CLI product. OpenCode shares its name with the company, and the generic
//! `acp` family has none.

/// Display name of the `codex` family.
pub const CODEX_DISPLAY_NAME: &str = "OpenAI";
/// Display name of the `claude` family.
pub const CLAUDE_DISPLAY_NAME: &str = "Anthropic";
/// Display name of the `google` family.
pub const GOOGLE_DISPLAY_NAME: &str = "Google";
/// Display name of the `grok` family.
pub const GROK_DISPLAY_NAME: &str = "xAI";
/// Display name of the `github` family.
pub const GITHUB_DISPLAY_NAME: &str = "GitHub";
/// Display name of the `opencode` family.
pub const OPENCODE_DISPLAY_NAME: &str = "OpenCode";
/// Display name of the `kiro` family.
pub const KIRO_DISPLAY_NAME: &str = "Kiro";
/// Display name of the `meta` family.
pub const META_DISPLAY_NAME: &str = "Meta";
/// Display name of the `pi` family.
pub const PI_DISPLAY_NAME: &str = "Pi";
/// Display name of the generic `acp` family.
pub const ACP_DISPLAY_NAME: &str = "ACP agent";

/// The display name of a known provider family, or `None` for a family this build does not know.
#[must_use]
pub fn provider_family_display_name(family_id: &str) -> Option<&'static str> {
    match family_id {
        "codex" => Some(CODEX_DISPLAY_NAME),
        "claude" => Some(CLAUDE_DISPLAY_NAME),
        "google" => Some(GOOGLE_DISPLAY_NAME),
        "grok" => Some(GROK_DISPLAY_NAME),
        "github" => Some(GITHUB_DISPLAY_NAME),
        "opencode" => Some(OPENCODE_DISPLAY_NAME),
        "kiro" => Some(KIRO_DISPLAY_NAME),
        "meta" => Some(META_DISPLAY_NAME),
        "pi" => Some(PI_DISPLAY_NAME),
        "acp" => Some(ACP_DISPLAY_NAME),
        _ => None,
    }
}

/// The word the family `family_id` adds to the name of an agent whose model another company
/// makes, as in `Opus 5.5 Copilot`: the product people know the provider by.
#[must_use]
pub fn provider_agent_suffix(family_id: &str) -> Option<&'static str> {
    match family_id {
        "github" => Some("Copilot"),
        "acp" => Some("ACP"),
        _ => provider_family_display_name(family_id),
    }
}
