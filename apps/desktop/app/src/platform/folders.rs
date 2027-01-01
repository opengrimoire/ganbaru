//! The private folders of this app.

use super::APP_IDENTIFIER;
use std::path::PathBuf;

/// The folders with device state, files that can be made again, and local data.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppFolders {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
}

impl AppFolders {
    /// The folders that the system gives to this app.
    ///
    /// # Errors
    ///
    /// Fails when the environment names no home folder.
    pub fn of_this_user() -> Result<Self, String> {
        Self::from_environment(|name| std::env::var_os(name).map(PathBuf::from))
    }

    /// The folders under the base directories of the XDG specification. A relative path is
    /// ignored, as the specification asks.
    #[cfg(not(windows))]
    fn from_environment(variable: impl Fn(&str) -> Option<PathBuf>) -> Result<Self, String> {
        let absolute = |name: &str| variable(name).filter(|path| path.is_absolute());
        let base = |name: &str, fallback: &str| {
            absolute(name)
                .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
                .map(|path| path.join(APP_IDENTIFIER))
                .ok_or_else(|| format!("neither {name} nor HOME names a folder"))
        };
        Ok(Self {
            config: base("XDG_CONFIG_HOME", ".config")?,
            cache: base("XDG_CACHE_HOME", ".cache")?,
            data: base("XDG_DATA_HOME", ".local/share")?,
        })
    }

    /// The folders under the roaming and local application data of the user.
    #[cfg(windows)]
    fn from_environment(variable: impl Fn(&str) -> Option<PathBuf>) -> Result<Self, String> {
        let base = |name: &str| {
            variable(name)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(APP_IDENTIFIER))
                .ok_or_else(|| format!("{name} names no folder"))
        };
        let local = base("LOCALAPPDATA")?;
        Ok(Self {
            config: base("APPDATA")?,
            cache: local.join("cache"),
            data: local.join("data"),
        })
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    fn folders(variables: &[(&str, &str)]) -> Result<AppFolders, String> {
        AppFolders::from_environment(|name| {
            variables
                .iter()
                .find(|(variable, _)| *variable == name)
                .map(|(_, value)| PathBuf::from(value))
        })
    }

    #[test]
    fn the_folders_carry_the_identity_of_this_app() {
        let found = folders(&[("HOME", "/home/alice"), ("XDG_CACHE_HOME", "/cache")]);
        assert_eq!(
            found,
            Ok(AppFolders {
                config: "/home/alice/.config/org.opengrimoire.ganbaru.gpui".into(),
                cache: "/cache/org.opengrimoire.ganbaru.gpui".into(),
                data: "/home/alice/.local/share/org.opengrimoire.ganbaru.gpui".into(),
            })
        );
    }

    #[test]
    fn a_relative_base_directory_is_ignored() {
        let found = folders(&[("HOME", "/home/alice"), ("XDG_CONFIG_HOME", "config")]);
        assert_eq!(
            found.map(|folders| folders.config),
            Ok("/home/alice/.config/org.opengrimoire.ganbaru.gpui".into())
        );
    }

    #[test]
    fn a_user_without_a_home_folder_is_an_error() {
        assert!(folders(&[]).is_err());
    }
}
