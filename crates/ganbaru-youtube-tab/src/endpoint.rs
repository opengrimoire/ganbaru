//! The private file that tells the messaging host where the app listens.

use crate::protocol::Token;
use ganbaru_atomic_files::{
    FileAccess, FinalSymlink, is_owned_by_current_user, read_regular_file_capped,
    remove_file_within, write_file_atomically,
};
use serde::{Deserialize, Serialize};
use std::{io, num::NonZeroU16, path::Path};

/// Name of the endpoint file in the app configuration directory.
pub const ENDPOINT_FILE: &str = "youtube-player-endpoint.json";

const ENDPOINT_FORMAT: u32 = 1;
const MAX_ENDPOINT_BYTES: u64 = 1_024;

/// Where one launch of the app listens, and the secret that proves access to this file.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    version: u32,
    pub port: NonZeroU16,
    pub token: Token,
    pub pid: u32,
}

impl Endpoint {
    /// Describes a listener of this process with a new token.
    ///
    /// # Errors
    ///
    /// Returns an error when the secure random generator is unavailable.
    pub fn new(port: NonZeroU16) -> io::Result<Self> {
        Ok(Self {
            version: ENDPOINT_FORMAT,
            port,
            token: Token::random()?,
            pid: std::process::id(),
        })
    }

    /// Replaces the endpoint file with one that only the current user can read.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be written.
    pub fn write(&self, config_dir: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        write_file_atomically(
            &config_dir.join(ENDPOINT_FILE),
            &bytes,
            FileAccess::OwnerOnly,
        )
    }

    /// Reads the endpoint of the running app.
    ///
    /// # Errors
    ///
    /// Returns an error when the file is missing, belongs to another user, or has another format.
    pub fn read(config_dir: &Path) -> io::Result<Self> {
        let path = config_dir.join(ENDPOINT_FILE);
        let bytes = read_regular_file_capped(&path, MAX_ENDPOINT_BYTES, FinalSymlink::Refuse)?;
        if !is_owned_by_current_user(&path)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the player endpoint belongs to another user",
            ));
        }
        let endpoint: Self = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if endpoint.version != ENDPOINT_FORMAT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported player endpoint format",
            ));
        }
        Ok(endpoint)
    }

    /// Removes the endpoint file unless another launch of the app has replaced it.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be removed.
    pub fn remove(&self, config_dir: &Path) -> io::Result<()> {
        match Self::read(config_dir) {
            Ok(current) if current == *self => remove_stale(config_dir),
            _ => Ok(()),
        }
    }
}

/// Removes an endpoint file that an earlier launch left behind.
///
/// # Errors
///
/// Returns an error when the file cannot be removed.
pub fn remove_stale(config_dir: &Path) -> io::Result<()> {
    remove_file_within(config_dir, &config_dir.join(ENDPOINT_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TemporaryDirectory(PathBuf);

    impl TemporaryDirectory {
        fn new() -> Self {
            let name = String::from(Token::random().unwrap());
            let path = std::env::temp_dir().join(format!("ganbaru-youtube-tab-{name}"));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TemporaryDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn endpoint(port: u16) -> Endpoint {
        Endpoint::new(NonZeroU16::new(port).unwrap()).unwrap()
    }

    #[test]
    fn an_endpoint_file_is_private_and_reads_back() {
        let directory = TemporaryDirectory::new();
        let endpoint = endpoint(4_321);
        endpoint.write(&directory.0).unwrap();
        assert_eq!(Endpoint::read(&directory.0).unwrap(), endpoint);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = std::fs::metadata(directory.0.join(ENDPOINT_FILE)).unwrap();
            assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_launch_removes_only_its_own_endpoint() {
        let directory = TemporaryDirectory::new();
        let (older, newer) = (endpoint(1_111), endpoint(2_222));
        older.write(&directory.0).unwrap();
        newer.write(&directory.0).unwrap();
        older.remove(&directory.0).unwrap();
        assert_eq!(Endpoint::read(&directory.0).unwrap(), newer);
        newer.remove(&directory.0).unwrap();
        assert!(Endpoint::read(&directory.0).is_err());
        newer.remove(&directory.0).unwrap();
        remove_stale(&directory.0).unwrap();
    }

    #[test]
    fn an_endpoint_of_another_format_is_refused() {
        let directory = TemporaryDirectory::new();
        let token = "a".repeat(64);
        for contents in [
            format!(r#"{{"version":2,"port":1,"token":"{token}","pid":1}}"#),
            format!(r#"{{"version":1,"port":0,"token":"{token}","pid":1}}"#),
            r#"{"version":1,"port":1,"token":"short","pid":1}"#.to_string(),
            " ".repeat(2_000),
        ] {
            std::fs::write(directory.0.join(ENDPOINT_FILE), contents).unwrap();
            assert!(Endpoint::read(&directory.0).is_err());
        }
    }
}
