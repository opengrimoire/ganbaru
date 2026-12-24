//! The builds the user's own enrolled devices and relay last reported during sync, so the updates
//! panel can name the ones that run an older release.
//!
//! Hubs note what an enrolled device reports in its hello, sessions note what a hub answers, and
//! the relay pass notes what the relay reports when it accepts the credential. Each pass merges
//! those observations into a device-local book with a schema version, kept to the devices the
//! selected authorization log still holds and the relay it names. Shared spaces of other people
//! report no build and are never recorded.

use ganbaru_atomic_files::{
    FileAccess, FinalSymlink, create_private_directories, read_regular_file_capped,
    write_file_atomically,
};
use ganbaru_sync_network::protocol::{BuildPlatform, PeerBuild, validate_app_version};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Schema version of the build book file; a file of another version is replaced.
pub const BUILD_BOOK_SCHEMA_VERSION: u32 = 1;

/// Largest build book file this installation writes or reads.
pub const MAX_BUILD_BOOK_BYTES: u64 = 64 * 1024;

/// Most devices the book keeps, well past any vault's enrolled devices.
pub const MAX_BUILD_BOOK_DEVICES: usize = 256;

/// How much newer a repeated observation of the same build must be to rewrite the file, so
/// every pass does not write it.
pub const OBSERVATION_STEP_MS: u64 = 10 * 60 * 1000;

/// Builds that enrolled devices reported to this device's hubs since the last pass took them.
#[derive(Clone, Debug, Default)]
pub struct HubBuildNotes(Arc<Mutex<BTreeMap<String, (PeerBuild, u64)>>>);

impl HubBuildNotes {
    /// Records that `device_id` reported running `build` at `now_ms`.
    pub fn note(&self, device_id: &str, build: PeerBuild, now_ms: u64) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(device_id.to_string(), (build, now_ms));
    }

    /// The noted builds, which the notes no longer hold afterwards.
    pub fn take(&self) -> BTreeMap<String, (PeerBuild, u64)> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What a relay pass learned about the relay's build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RelayBuildNote {
    /// The pass did not reach the relay, so the recorded build stays.
    #[default]
    Unknown,
    /// The space names no relay.
    Unconfigured,
    /// The relay with this certificate fingerprint accepted the pass and reported `version`,
    /// or no version for a build made outside a release.
    Reached {
        fingerprint: [u8; 32],
        version: Option<String>,
    },
}

/// One recorded build of an enrolled device.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObservedBuild {
    pub app_version: String,
    pub platform: BuildPlatform,
    /// When this device last saw the build, in Unix milliseconds.
    pub observed_ms: u64,
}

/// The recorded build of the vault's relay.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObservedRelay {
    /// Hex of the relay certificate fingerprint the build was seen behind.
    pub fingerprint: String,
    pub version: String,
    /// When this device last saw the build, in Unix milliseconds.
    pub observed_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BuildBookFile {
    schema_version: u32,
    devices: BTreeMap<String, ObservedBuild>,
    relay: Option<ObservedRelay>,
}

/// The builds of one vault's enrolled devices and relay, as this device last saw them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildBook {
    pub devices: BTreeMap<String, ObservedBuild>,
    pub relay: Option<ObservedRelay>,
}

impl BuildBook {
    /// Records that `device_id` runs `build`, seen at `observed_ms`. Returns whether the book
    /// changed enough to write: a new device or build, or the same build seen at least
    /// [`OBSERVATION_STEP_MS`] later.
    pub fn observe(&mut self, device_id: &str, build: &PeerBuild, observed_ms: u64) -> bool {
        if build.validate().is_err() {
            return false;
        }
        if let Some(known) = self.devices.get_mut(device_id)
            && known.app_version == build.app_version
            && known.platform == build.platform
        {
            if observed_ms < known.observed_ms.saturating_add(OBSERVATION_STEP_MS) {
                return false;
            }
            known.observed_ms = observed_ms;
            return true;
        }
        self.devices.insert(
            device_id.to_string(),
            ObservedBuild {
                app_version: build.app_version.clone(),
                platform: build.platform,
                observed_ms,
            },
        );
        true
    }

    /// Applies what a relay pass learned at `observed_ms`. Returns whether the book changed
    /// enough to write.
    pub fn observe_relay(&mut self, note: &RelayBuildNote, observed_ms: u64) -> bool {
        let relay = match note {
            RelayBuildNote::Unknown => return false,
            RelayBuildNote::Unconfigured | RelayBuildNote::Reached { version: None, .. } => None,
            RelayBuildNote::Reached {
                fingerprint,
                version: Some(version),
            } => {
                if validate_app_version(version).is_err() {
                    return false;
                }
                Some(ObservedRelay {
                    fingerprint: ganbaru_sync_contracts::ids::hex(fingerprint),
                    version: version.clone(),
                    observed_ms,
                })
            }
        };
        match (&mut self.relay, relay) {
            (Some(known), Some(seen))
                if known.fingerprint == seen.fingerprint && known.version == seen.version =>
            {
                if seen.observed_ms < known.observed_ms.saturating_add(OBSERVATION_STEP_MS) {
                    return false;
                }
                known.observed_ms = seen.observed_ms;
                true
            }
            (None, None) => false,
            (slot, seen) => {
                *slot = seen;
                true
            }
        }
    }

    /// Keeps the devices in `members`, dropping removed devices and this device itself.
    /// Returns whether any were dropped.
    pub fn retain_members(&mut self, members: &BTreeSet<String>, own_device_id: &str) -> bool {
        let before = self.devices.len();
        self.devices
            .retain(|device_id, _| device_id != own_device_id && members.contains(device_id));
        self.devices.len() != before
    }

    /// Reads the book at `path`, empty when the file does not exist. Refuses a file that is too
    /// large, does not parse, has another schema version, or holds malformed entries.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = match read_regular_file_capped(path, MAX_BUILD_BOOK_BYTES, FinalSymlink::Refuse)
        {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("read sync build book: {error}")),
        };
        let file: BuildBookFile = serde_json::from_slice(&bytes)
            .map_err(|error| format!("parse sync build book: {error}"))?;
        if file.schema_version != BUILD_BOOK_SCHEMA_VERSION {
            return Err("sync build book has an unsupported schema version".to_string());
        }
        if file.devices.len() > MAX_BUILD_BOOK_DEVICES {
            return Err("sync build book holds too many devices".to_string());
        }
        for (device_id, build) in &file.devices {
            ganbaru_sync_network::protocol::validate_identifier("build device id", device_id)
                .and_then(|()| validate_app_version(&build.app_version))
                .map_err(|error| format!("sync build book holds a malformed entry: {error}"))?;
        }
        if let Some(relay) = &file.relay {
            validate_app_version(&relay.version)
                .map_err(|error| format!("sync build book holds a malformed relay: {error}"))?;
        }
        Ok(Self {
            devices: file.devices,
            relay: file.relay,
        })
    }

    /// Writes the book to `path`, owner-only and atomically.
    pub fn store(&self, path: &Path) -> Result<(), String> {
        let file = BuildBookFile {
            schema_version: BUILD_BOOK_SCHEMA_VERSION,
            devices: self.devices.clone(),
            relay: self.relay.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| format!("encode sync build book: {error}"))?;
        if let Some(parent) = path.parent() {
            create_private_directories(parent)
                .map_err(|error| format!("create sync build book directory: {error}"))?;
        }
        write_file_atomically(path, &bytes, FileAccess::OwnerOnly)
            .map_err(|error| format!("write sync build book: {error}"))
    }
}

/// Serializes updates of build books within this process.
static BUILD_BOOK_LOCK: Mutex<()> = Mutex::new(());

/// Applies `change` to the build book at `path`, writes it when `change` reports a change, and
/// returns the book. A damaged or outdated book starts over, since it only holds observations.
pub fn update_build_book(
    path: &Path,
    change: impl FnOnce(&mut BuildBook) -> bool,
) -> Result<BuildBook, String> {
    let _guard = BUILD_BOOK_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let (mut book, damaged) = match BuildBook::load(path) {
        Ok(book) => (book, false),
        Err(error) => {
            eprintln!("sync: {error}; starting a new build book");
            (BuildBook::default(), true)
        }
    };
    if change(&mut book) || damaged {
        book.store(path)?;
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(version: &str) -> PeerBuild {
        PeerBuild {
            app_version: version.to_string(),
            platform: BuildPlatform::Android,
        }
    }

    #[test]
    fn a_repeated_build_rewrites_the_book_only_after_a_step() {
        let mut book = BuildBook::default();
        assert!(book.observe("phone", &build("1.2.0"), 1_000));
        assert!(!book.observe("phone", &build("1.2.0"), 1_000 + OBSERVATION_STEP_MS - 1));
        assert_eq!(book.devices["phone"].observed_ms, 1_000);
        assert!(book.observe("phone", &build("1.2.0"), 1_000 + OBSERVATION_STEP_MS));
        assert!(book.observe("phone", &build("1.3.0"), 1_000 + OBSERVATION_STEP_MS + 1));
        assert_eq!(book.devices["phone"].app_version, "1.3.0");
        assert!(!book.observe("phone", &build(""), 9_999_999));
        assert_eq!(book.devices["phone"].app_version, "1.3.0");
    }

    #[test]
    fn removed_devices_and_this_device_leave_the_book() {
        let mut book = BuildBook::default();
        for device in ["laptop", "phone", "old-phone"] {
            book.observe(device, &build("1.2.0"), 1_000);
        }
        let members = BTreeSet::from(["laptop".to_string(), "phone".to_string()]);
        assert!(book.retain_members(&members, "laptop"));
        assert_eq!(
            book.devices.keys().collect::<Vec<_>>(),
            vec![&"phone".to_string()]
        );
        assert!(!book.retain_members(&members, "laptop"));
    }

    #[test]
    fn the_relay_build_follows_the_configured_relay() {
        let mut book = BuildBook::default();
        let reached = |fingerprint: u8, version: Option<&str>| RelayBuildNote::Reached {
            fingerprint: [fingerprint; 32],
            version: version.map(str::to_string),
        };
        assert!(book.observe_relay(&reached(1, Some("1.2.0")), 1_000));
        assert!(!book.observe_relay(&RelayBuildNote::Unknown, 2_000));
        assert!(!book.observe_relay(&reached(1, Some("1.2.0")), 2_000));
        assert!(book.observe_relay(&reached(2, Some("1.2.0")), 3_000));
        assert_eq!(
            book.relay.as_ref().map(|relay| relay.fingerprint.clone()),
            Some(ganbaru_sync_contracts::ids::hex(&[2u8; 32]))
        );
        assert!(book.observe_relay(&reached(2, None), 4_000));
        assert_eq!(book.relay, None);
        book.observe_relay(&reached(2, Some("1.2.0")), 5_000);
        assert!(book.observe_relay(&RelayBuildNote::Unconfigured, 6_000));
        assert_eq!(book.relay, None);
    }

    #[test]
    fn the_book_round_trips_and_refuses_another_schema_version() {
        let dir = std::env::temp_dir().join(format!("ganbaru-sync-builds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("sync").join("builds.json");
        let book = update_build_book(&path, |book| {
            book.observe("phone", &build("1.2.0-beta.1"), 1_000)
        })
        .expect("record a build");
        assert_eq!(BuildBook::load(&path), Ok(book.clone()));
        let text = std::fs::read_to_string(&path).expect("read the book");
        std::fs::write(
            &path,
            text.replace("\"schemaVersion\": 1", "\"schemaVersion\": 9"),
        )
        .expect("write another schema version");
        assert!(BuildBook::load(&path).is_err());
        let fresh = update_build_book(&path, |_| false).expect("start over");
        assert_eq!(fresh, BuildBook::default());
        assert_eq!(BuildBook::load(&path), Ok(BuildBook::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
