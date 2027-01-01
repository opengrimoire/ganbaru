//! The command line of this app.

use std::ffi::OsString;
use std::path::PathBuf;

/// What the command line asks for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Launch {
    /// The seeded vault to open.
    pub vault: PathBuf,
}

const USAGE: &str = "usage: ganbaru-gpui --vault <folder of a seeded vault>";

impl Launch {
    /// Reads `arguments`, without the name of the program.
    ///
    /// # Errors
    ///
    /// Fails with a readable message when the vault is missing or an argument is unknown.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let mut vault = None;
        while let Some(argument) = arguments.next() {
            if argument != "--vault" || vault.is_some() {
                return Err(format!(
                    "unexpected argument {}; {USAGE}",
                    argument.display()
                ));
            }
            let path = arguments
                .next()
                .filter(|path| !path.is_empty())
                .ok_or_else(|| format!("--vault needs a folder; {USAGE}"))?;
            vault = Some(PathBuf::from(path));
        }
        vault
            .map(|vault| Self { vault })
            .ok_or_else(|| format!("no vault was named; {USAGE}"))
    }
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
        ] {
            let refusal = parse(arguments).expect_err("an invalid command line");
            assert!(refusal.contains("usage:"), "{refusal}");
        }
    }
}
