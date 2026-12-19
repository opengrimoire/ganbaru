//! The version window of one protocol family, and which side a version mismatch asks to update.
//!
//! Every family that numbers its versions (the sync network control protocol, the relay protocol,
//! the operation format, the vault manifest, mailbox messages, proposals, and discovery
//! records) accepts the versions between its minimum supported version and its current one
//! through [`VersionWindow::check`]. A refusal names both versions and the older side, so the
//! interface can say who needs an update. `docs/data/version-policy.md` owns the rules for
//! moving either bound.

use serde::Serialize;

/// The versions of one protocol family this build reads, from `minimum` to `current`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionWindow {
    /// The oldest version this build still reads.
    pub minimum: u16,
    /// The version this build writes.
    pub current: u16,
}

/// Which side of a version mismatch is older and needs an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OlderSide {
    /// This build is older than the version it was handed.
    Local,
    /// The other side wrote a version older than this build still reads.
    Remote,
}

/// A version outside the window, with both versions for the refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionGap {
    /// The family's name in refusal text.
    pub family: &'static str,
    /// The window of this build.
    pub local: VersionWindow,
    /// The version the other side wrote.
    pub remote: u16,
}

impl VersionWindow {
    /// A window that reads `current` alone.
    pub const fn exact(current: u16) -> Self {
        Self {
            minimum: current,
            current,
        }
    }

    /// Whether this build reads `remote`.
    pub const fn accepts(self, remote: u16) -> bool {
        self.minimum <= remote && remote <= self.current
    }

    /// Accepts `remote` inside the window, or reports the gap for `family`.
    pub fn check(self, family: &'static str, remote: u16) -> Result<(), VersionGap> {
        if self.accepts(remote) {
            return Ok(());
        }
        Err(VersionGap {
            family,
            local: self,
            remote,
        })
    }
}

impl VersionGap {
    /// The side that needs an update: this build when the other side is newer than it reads,
    /// the other side when it is older than this build still reads.
    pub fn older(&self) -> OlderSide {
        if self.remote > self.local.current {
            OlderSide::Local
        } else {
            OlderSide::Remote
        }
    }
}

impl std::fmt::Display for VersionGap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let VersionWindow { minimum, current } = self.local;
        let side = match self.older() {
            OlderSide::Local => "this device needs an update",
            OlderSide::Remote => "the other side needs an update",
        };
        if minimum == current {
            write!(
                formatter,
                "{} version {} is not {current}; {side}",
                self.family, self.remote
            )
        } else {
            write!(
                formatter,
                "{} version {} is outside {minimum} to {current}; {side}",
                self.family, self.remote
            )
        }
    }
}

impl std::error::Error for VersionGap {}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: VersionWindow = VersionWindow {
        minimum: 3,
        current: 5,
    };

    #[test]
    fn a_window_reads_every_version_from_its_minimum_to_its_current() {
        for version in 3..=5 {
            assert!(WINDOW.check("relay protocol", version).is_ok());
        }
    }

    #[test]
    fn a_newer_version_asks_this_device_to_update_and_an_older_one_the_other_side() {
        let newer = WINDOW.check("relay protocol", 6).unwrap_err();
        assert_eq!(newer.older(), OlderSide::Local);
        assert_eq!(
            newer.to_string(),
            "relay protocol version 6 is outside 3 to 5; this device needs an update"
        );
        let older = WINDOW.check("relay protocol", 2).unwrap_err();
        assert_eq!(older.older(), OlderSide::Remote);
        assert_eq!(
            older.to_string(),
            "relay protocol version 2 is outside 3 to 5; the other side needs an update"
        );
    }

    #[test]
    fn an_exact_window_names_its_one_version() {
        let gap = VersionWindow::exact(4)
            .check("operation format", 9)
            .unwrap_err();
        assert_eq!(
            gap.to_string(),
            "operation format version 9 is not 4; this device needs an update"
        );
    }
}
