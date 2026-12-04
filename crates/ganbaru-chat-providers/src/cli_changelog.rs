//! The release notes each provider publishes for its CLI.
//!
//! A family links to the notes of one release only where the provider keeps a stable address
//! per version; otherwise it links to its changelog page. A family whose provider publishes no
//! changelog for its CLI has no link. Every address here is also listed in the opener
//! allowlist of the desktop capability, which only opens the exact pages and patterns it names.

/// Where a family's release notes live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Changelog {
    /// One page with an anchor per release, named by the version with its dots as dashes.
    DashedAnchor { page: &'static str },
    /// One page per release, at `prefix` followed by the version.
    PerRelease { prefix: &'static str },
    /// One page for every release, with no stable address per version.
    Page { page: &'static str },
}

/// Claude Code's changelog, whose headings carry ids such as `2-1-337`.
const CLAUDE: Changelog = Changelog::DashedAnchor {
    page: "https://code.claude.com/docs/en/changelog",
};
/// Codex CLI publishes the notes of each release on its GitHub release, tagged `rust-v<version>`.
const CODEX: Changelog = Changelog::PerRelease {
    prefix: "https://github.com/openai/codex/releases/tag/rust-v",
};
/// OpenCode publishes the notes of each release on its GitHub release, tagged `v<version>`.
const OPENCODE: Changelog = Changelog::PerRelease {
    prefix: "https://github.com/anomalyco/opencode/releases/tag/v",
};
/// Grok Build's changelog, which has no anchor per release.
const GROK: Changelog = Changelog::Page {
    page: "https://x.ai/changelog/build",
};

/// The changelog of `family_id`, or `None` when its provider publishes none for the CLI.
/// Cursor's CLI changelog address now leads to another product's documentation, so it has
/// none, as has a generic ACP agent.
fn changelog(family_id: &str) -> Option<Changelog> {
    match family_id {
        "claude" => Some(CLAUDE),
        "codex" => Some(CODEX),
        "opencode" => Some(OPENCODE),
        "grok" => Some(GROK),
        _ => None,
    }
}

/// The address of the notes for `version` of `family_id`'s CLI, or of its changelog page when
/// the provider has no address per release.
///
/// `version` must already be a plain version, such as the one an update check offers, since it
/// becomes part of the address.
pub(crate) fn changelog_url(family_id: &str, version: &str) -> Option<String> {
    let plain = !version.is_empty()
        && version.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+')
        });
    match changelog(family_id)? {
        Changelog::DashedAnchor { page } if plain => {
            Some(format!("{page}#{}", version.replace('.', "-")))
        }
        Changelog::DashedAnchor { page } | Changelog::Page { page } => Some(page.to_string()),
        Changelog::PerRelease { prefix } => plain.then(|| format!("{prefix}{version}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_links_the_anchor_of_the_release() {
        assert_eq!(
            changelog_url("claude", "2.1.337").as_deref(),
            Some("https://code.claude.com/docs/en/changelog#2-1-337")
        );
    }

    #[test]
    fn codex_and_opencode_link_the_release_tag() {
        assert_eq!(
            changelog_url("codex", "0.174.0").as_deref(),
            Some("https://github.com/openai/codex/releases/tag/rust-v0.174.0")
        );
        assert_eq!(
            changelog_url("opencode", "1.19.5").as_deref(),
            Some("https://github.com/anomalyco/opencode/releases/tag/v1.19.5")
        );
    }

    #[test]
    fn grok_links_its_changelog_page_for_every_release() {
        assert_eq!(
            changelog_url("grok", "1.0.92").as_deref(),
            Some("https://x.ai/changelog/build")
        );
    }

    #[test]
    fn families_without_a_published_changelog_have_no_link() {
        assert_eq!(changelog_url("cursor", "2026.11.11"), None);
        assert_eq!(changelog_url("acp", "1.0.0"), None);
        assert_eq!(changelog_url("unknown", "1.0.0"), None);
    }

    #[test]
    fn a_version_that_could_change_the_address_never_becomes_part_of_it() {
        assert_eq!(changelog_url("codex", "1.0.0/../../x"), None);
        assert_eq!(changelog_url("opencode", ""), None);
        assert_eq!(changelog_url("codex", "1.0.0?x=1"), None);
        assert_eq!(
            changelog_url("claude", "2.1.0#top").as_deref(),
            Some("https://code.claude.com/docs/en/changelog")
        );
    }
}
