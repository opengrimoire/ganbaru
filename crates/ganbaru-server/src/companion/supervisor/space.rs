//! How much disk the companion's folder uses and how much is left for the vault.
//!
//! The folder is the companion's to fill, so nothing in it is opened or followed: only the
//! sizes of its entries are read, and only up to the number an honest companion never reaches.

use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const GIB: u64 = 1024 * 1024 * 1024;
/// Free space a running companion must leave.
const FREE_FLOOR_BYTES: u64 = GIB;
/// Free space a start needs, above the floor so that a companion does not stop right away.
const FREE_TO_START_BYTES: u64 = FREE_FLOOR_BYTES + GIB / 4;
/// Most an honest folder holds: the largest database, its journal, and room.
const MAX_FOLDER_BYTES: u64 = 8 * GIB;
/// Most entries of an honest folder, which has the database, its journal, and the identity.
pub(super) const MAX_FOLDER_ENTRIES: usize = 64;
/// Growth between two checks that only a companion filling the disk on purpose reaches when
/// the disk is nearly full.
const MAX_GROWTH_BYTES: u64 = GIB / 2;
/// What the kernel counts blocks in.
const BLOCK_BYTES: u64 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Usage {
    /// Bytes this process may still write next to the folder.
    pub(super) free: u64,
    /// Bytes the folder holds.
    pub(super) held: u64,
    /// Entries of the folder, counted up to one more than allowed.
    pub(super) entries: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Fine,
    /// Something filled the disk. The folder is worth keeping.
    Low,
    /// The folder is not what an honest companion leaves, so it goes.
    Discard,
}

impl Usage {
    /// Reads the usage of `folder`, which may not exist yet, on the disk of `parent`.
    pub(super) fn read(parent: &Path, folder: &Path) -> io::Result<Self> {
        let disk = rustix::fs::statvfs(parent)?;
        let mut usage = Self {
            free: disk.f_bavail.saturating_mul(disk.f_frsize),
            held: 0,
            entries: 0,
        };
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(usage),
            Err(error) => return Err(error),
        };
        for entry in entries.take(MAX_FOLDER_ENTRIES + 1) {
            usage.entries += 1;
            match entry?.metadata() {
                Ok(metadata) => {
                    let bytes = metadata.blocks().saturating_mul(BLOCK_BYTES);
                    usage.held = usage.held.saturating_add(bytes);
                }
                // The companion removes its journal while it works.
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(usage)
    }

    fn is_dishonest(self) -> bool {
        self.held > MAX_FOLDER_BYTES || self.entries > MAX_FOLDER_ENTRIES
    }

    /// Whether a companion may start.
    pub(super) fn before_start(self) -> Verdict {
        if self.is_dishonest() {
            Verdict::Discard
        } else if self.free < FREE_TO_START_BYTES {
            Verdict::Low
        } else {
            Verdict::Fine
        }
    }

    /// Whether a running companion may go on, when the folder held `before` at the last check.
    pub(super) fn while_running(self, before: u64) -> Verdict {
        let low = self.free < FREE_FLOOR_BYTES;
        // Keeping the folder of a companion that ran the disk full would leave the vault
        // without space for good.
        let filled = low && self.held.saturating_sub(before) > MAX_GROWTH_BYTES;
        if self.is_dishonest() || filled {
            Verdict::Discard
        } else if low {
            Verdict::Low
        } else {
            Verdict::Fine
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

    fn usage(free: u64, held: u64, entries: usize) -> Usage {
        Usage {
            free,
            held,
            entries,
        }
    }

    #[test]
    fn the_folder_is_kept_when_the_disk_is_full_and_discarded_when_it_is_dishonest() {
        for (usage, before_start, running) in [
            (usage(2 * GIB, 5 * GIB, 5), Verdict::Fine, Verdict::Fine),
            (usage(GIB, 5 * GIB, 5), Verdict::Low, Verdict::Fine),
            (usage(GIB - 1, 5 * GIB, 5), Verdict::Low, Verdict::Low),
            (
                usage(9 * GIB, 8 * GIB + 1, 5),
                Verdict::Discard,
                Verdict::Discard,
            ),
            (usage(9 * GIB, 0, 65), Verdict::Discard, Verdict::Discard),
        ] {
            assert_eq!(usage.before_start(), before_start, "{usage:?}");
            assert_eq!(usage.while_running(usage.held), running, "{usage:?}");
        }
    }

    #[test]
    fn a_companion_that_runs_the_disk_full_loses_its_folder() {
        let filled = usage(0, 3 * GIB, 5);
        assert_eq!(filled.while_running(0), Verdict::Discard);
        // The disk filled up while the companion stored next to nothing.
        assert_eq!(filled.while_running(3 * GIB - 1024), Verdict::Low);
    }

    #[test]
    fn links_are_counted_and_never_followed() {
        let scene = TempDir::new();
        let folder = scene.path().join("companion");
        let missing = Usage::read(scene.path(), &folder).unwrap();
        assert_eq!((missing.held, missing.entries), (0, 0));
        assert!(missing.free > 0);

        std::fs::create_dir(&folder).unwrap();
        let vault = scene.path().join("vault");
        std::fs::write(&vault, vec![1; 1024 * 1024]).unwrap();
        std::fs::write(folder.join("relay.sqlite"), vec![1; 100_000]).unwrap();
        std::os::unix::fs::symlink(&vault, folder.join("link")).unwrap();
        let read = Usage::read(scene.path(), &folder).unwrap();
        assert_eq!(read.entries, 2);
        assert!((100_000..200_000).contains(&read.held), "{read:?}");

        for index in 0..200 {
            std::fs::write(folder.join(index.to_string()), []).unwrap();
        }
        let read = Usage::read(scene.path(), &folder).unwrap();
        assert_eq!(read.entries, MAX_FOLDER_ENTRIES + 1);
        assert_eq!(read.before_start(), Verdict::Discard);
    }
}
