//! The release notes each provider publishes for its CLI.
//!
//! A family links to the notes of one release only where the provider keeps a stable address
//! per version; otherwise it links to its changelog page. A family whose provider publishes no
//! changelog for its CLI has no link. Every address here is also listed in the opener
//! allowlist of the desktop capability, which only opens the exact pages and patterns it names.

use crate::family::provider_family;

/// Where a family's release notes live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Changelog {
    /// One page with an anchor per release, named by the version with its dots as dashes.
    DashedAnchor { page: &'static str },
    /// One page per release, at `prefix` followed by the version.
    PerRelease { prefix: &'static str },
    /// One page for every release, with no stable address per version.
    Page { page: &'static str },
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
    match provider_family(family_id)?.changelog? {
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
        assert_eq!(
            changelog_url("github", "1.0.129").as_deref(),
            Some("https://github.com/github/copilot-cli/releases/tag/v1.0.129")
        );
        assert_eq!(
            changelog_url("pi", "1.10.0").as_deref(),
            Some("https://github.com/earendil-works/pi/releases/tag/v1.10.0")
        );
    }

    #[test]
    fn families_without_release_pages_link_their_changelog_page_for_every_release() {
        assert_eq!(
            changelog_url("google", "1.6.1").as_deref(),
            Some("https://antigravity.google/docs/changelog/")
        );
        assert_eq!(
            changelog_url("grok", "2.0.25").as_deref(),
            Some("https://grok.com/product/build/changelog")
        );
        assert_eq!(
            changelog_url("kiro", "3.13.0").as_deref(),
            Some("https://kiro.dev/changelog/cli/")
        );
        assert_eq!(
            changelog_url("meta", "1.5.1").as_deref(),
            Some("https://dev.meta.ai/docs/muse-code/changelog")
        );
    }

    #[test]
    fn families_without_a_published_changelog_have_no_link() {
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

    #[test]
    fn the_desktop_opener_allows_every_changelog_address() {
        let capability = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/client/src-tauri/capabilities/desktop.json");
        let capability = std::fs::read_to_string(capability).expect("desktop capability");
        for changelog in crate::family::PROVIDER_FAMILIES
            .into_iter()
            .filter_map(|family| family.changelog)
        {
            let pattern = match changelog {
                Changelog::DashedAnchor { page } => format!("{page}#*"),
                Changelog::PerRelease { prefix } => format!("{prefix}*"),
                Changelog::Page { page } => page.to_string(),
            };
            let entry = format!("\"url\": \"{pattern}\"");
            assert!(capability.contains(&entry), "{pattern}");
        }
    }
}
