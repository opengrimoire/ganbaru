//! The command line of this app.

use ganbaru_theme_tokens::{BUILT_IN_THEMES, Theme};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// What the command line asks for.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The seeded vault to open.
    pub vault: PathBuf,
    /// The theme to draw with, or the one that fits the system.
    pub theme: Option<&'static Theme>,
}

const USAGE: &str =
    "usage: ganbaru-gpui --vault <folder of a seeded vault> [--theme <id of a built-in theme>]";

impl Launch {
    /// Reads `arguments`, without the name of the program.
    ///
    /// # Errors
    ///
    /// Fails with a readable message when the vault is missing or an argument is unknown.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let mut vault = None;
        let mut theme = None;
        while let Some(argument) = arguments.next() {
            let mut value = |what: &str| {
                arguments
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| format!("{} needs {what}; {USAGE}", argument.display()))
            };
            match argument.to_str() {
                Some("--vault") if vault.is_none() => {
                    vault = Some(PathBuf::from(value("a folder")?));
                }
                Some("--theme") if theme.is_none() => {
                    theme = Some(named_theme(&value("a theme")?)?);
                }
                _ => {
                    return Err(format!(
                        "unexpected argument {}; {USAGE}",
                        argument.display()
                    ));
                }
            }
        }
        vault
            .map(|vault| Self { vault, theme })
            .ok_or_else(|| format!("no vault was named; {USAGE}"))
    }
}

fn named_theme(id: &OsStr) -> Result<&'static Theme, String> {
    id.to_str().and_then(Theme::by_id).ok_or_else(|| {
        let known = BUILT_IN_THEMES.each_ref().map(|theme| theme.id).join(", ");
        format!("{} is no built-in theme ({known}); {USAGE}", id.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Launch, String> {
        Launch::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn the_vault_comes_from_its_option() {
        let launch = parse(&["--vault", "/vaults/tiny"]).expect("a complete command line");
        assert_eq!(launch.vault, PathBuf::from("/vaults/tiny"));
        assert!(launch.theme.is_none());
    }

    #[test]
    fn a_built_in_theme_can_be_named() {
        for theme in &BUILT_IN_THEMES {
            let launch = parse(&["--theme", theme.id, "--vault", "/a"]).expect("a known theme");
            assert_eq!(launch.theme.map(|theme| theme.id), Some(theme.id));
        }
    }

    #[test]
    fn an_incomplete_or_unknown_command_line_is_refused() {
        for arguments in [
            &[][..],
            &["--vault"],
            &["--vault", ""],
            &["/vaults/tiny"],
            &["--vault", "/a", "--vault", "/b"],
            &["--vault", "/a", "--other"],
            &["--vault", "/a", "--theme"],
            &["--vault", "/a", "--theme", "no-such-theme"],
            &["--vault", "/a", "--theme", "dark", "--theme", "dark"],
        ] {
            let refusal = parse(arguments).expect_err("an invalid command line");
            assert!(refusal.contains("usage:"), "{refusal}");
        }
    }
}
