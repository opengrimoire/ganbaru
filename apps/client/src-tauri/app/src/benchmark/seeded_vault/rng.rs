//! Seeded randomness, identifiers, order keys, and timestamps for the seeded vault builder.
//!
//! Everything here derives from a [`SplitMix64`] stream or an explicit anchor, so a build with
//! the same seed and anchor writes the same bytes. Nothing reads the wall clock.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use ganbaru_sync_contracts::OrderKey;

/// The SplitMix64 generator: a 64-bit state advanced by a fixed odd constant and mixed by two
/// multiply and shift rounds. Small, fast, and stable across platforms, which is all a
/// deterministic fixture needs. It is not a cryptographic source.
#[derive(Clone, Debug)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// A generator that starts from `seed`.
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// An independent stream for one domain, so adding rows to one domain never shifts the
    /// values another domain draws.
    pub(crate) fn fork(seed: u64, domain: &str) -> Self {
        let mut mixed = seed;
        for byte in domain.bytes() {
            mixed = Self::new(mixed ^ u64::from(byte)).next_u64();
        }
        Self::new(mixed)
    }

    /// The next 64 random bits.
    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A value in `0..bound`, or zero when `bound` is zero. The modulo bias is irrelevant at
    /// fixture bounds.
    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            0
        } else {
            self.next_u64() % bound
        }
    }

    /// A value in `low..=high`.
    pub(crate) fn range(&mut self, low: i64, high: i64) -> i64 {
        let span = u64::try_from(high - low).unwrap_or(0) + 1;
        low + i64::try_from(self.below(span)).unwrap_or(0)
    }

    /// True with `percent` percent probability.
    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    /// A random UUID in the version 4 layout, the shape Notes, Quick notes, Projects, and
    /// Calendar give their row ids.
    pub(crate) fn uuid(&mut self) -> String {
        let high = self.next_u64();
        let low = self.next_u64();
        let high = (high & 0xFFFF_FFFF_FFFF_0FFF) | 0x0000_0000_0000_4000;
        let low = (low & 0x3FFF_FFFF_FFFF_FFFF) | 0x8000_0000_0000_0000;
        format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            high >> 32,
            (high >> 16) & 0xFFFF,
            high & 0xFFFF,
            low >> 48,
            low & 0xFFFF_FFFF_FFFF
        )
    }

    /// `bytes` random bytes as lowercase hexadecimal.
    pub(crate) fn hex(&mut self, bytes: usize) -> String {
        let mut out = String::with_capacity(bytes * 2);
        while out.len() < bytes * 2 {
            out.push_str(&format!("{:016x}", self.next_u64()));
        }
        out.truncate(bytes * 2);
        out
    }

    /// One item of `items`.
    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = usize::try_from(self.below(items.len() as u64)).unwrap_or(0);
        &items[index]
    }

    /// A short sentence of fixture words, between `min` and `max` words long.
    pub(crate) fn sentence(&mut self, min: i64, max: i64) -> String {
        let count = self.range(min, max);
        let mut words = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        for index in 0..count {
            let word = *self.pick(WORDS);
            if index == 0 {
                let mut chars = word.chars();
                let first = chars.next().map(|c| c.to_ascii_uppercase());
                words.push(first.into_iter().chain(chars).collect::<String>());
            } else {
                words.push(word.to_string());
            }
        }
        words.join(" ")
    }
}

/// Fixture vocabulary. Plain ASCII words so search folding and byte lengths stay predictable.
const WORDS: &[&str] = &[
    "plan",
    "review",
    "draft",
    "focus",
    "meeting",
    "design",
    "budget",
    "release",
    "sprint",
    "garden",
    "kitchen",
    "travel",
    "invoice",
    "report",
    "lecture",
    "chapter",
    "notes",
    "sketch",
    "outline",
    "client",
    "launch",
    "estimate",
    "research",
    "summary",
    "workshop",
    "deadline",
    "feedback",
    "metrics",
    "roadmap",
    "backlog",
    "bugfix",
    "refactor",
    "proposal",
    "contract",
    "schedule",
    "follow",
    "check",
    "update",
    "write",
    "read",
    "call",
    "email",
    "prepare",
    "morning",
    "evening",
    "weekly",
    "monthly",
    "quarter",
    "project",
    "team",
    "music",
    "calendar",
    "habit",
    "exercise",
    "recipe",
    "groceries",
    "library",
    "museum",
    "concert",
    "dentist",
];

/// The order key at zero-based `position` in a list, in the rank shape migrations give
/// existing rows.
pub(crate) fn rank_key(position: usize) -> Result<String, String> {
    let position = u32::try_from(position).map_err(|_| "order key position overflow")?;
    OrderKey::rank(position)
        .map(|key| key.as_str().to_string())
        .map_err(|error| format!("order key at {position}: {error}"))
}

/// Midnight UTC of the anchor date, the end of every seeded history.
pub(crate) fn anchor_instant(anchor: NaiveDate) -> DateTime<Utc> {
    anchor
        .and_hms_opt(0, 0, 0)
        .map(|naive| naive.and_utc())
        .unwrap_or_default()
}

/// The instant `minutes` after `base`.
pub(crate) fn plus_minutes(base: DateTime<Utc>, minutes: i64) -> DateTime<Utc> {
    base + Duration::minutes(minutes)
}

/// The app's stored timestamp shape, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
pub(crate) fn stamp(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// The Calendar instant shape, `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn instant(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The date shape, `YYYY-MM-DD`.
pub(crate) fn date(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%d").to_string()
}

/// Milliseconds since the Unix epoch.
pub(crate) fn millis(at: DateTime<Utc>) -> i64 {
    at.timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix_matches_the_reference_sequence() {
        // Reference values of SplitMix64 seeded with zero.
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    }

    #[test]
    fn forks_are_independent_and_stable() {
        let mut a = SplitMix64::fork(7, "calendar");
        let mut b = SplitMix64::fork(7, "calendar");
        let mut c = SplitMix64::fork(7, "notes");
        let first = a.next_u64();
        assert_eq!(first, b.next_u64());
        assert_ne!(first, c.next_u64());
    }

    #[test]
    fn uuids_have_the_version_four_layout() {
        let mut rng = SplitMix64::new(42);
        for _ in 0..100 {
            let id = rng.uuid();
            assert_eq!(id.len(), 36);
            assert_eq!(&id[14..15], "4");
            assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"), "{id}");
        }
    }

    #[test]
    fn ranges_stay_inside_their_bounds() {
        let mut rng = SplitMix64::new(3);
        for _ in 0..1000 {
            let value = rng.range(-2, 5);
            assert!((-2..=5).contains(&value));
        }
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.range(4, 4), 4);
    }

    #[test]
    fn rank_keys_sort_in_position_order() {
        let keys: Vec<String> = (0..500).map(|i| rank_key(i).unwrap()).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert!(rank_key(238_328).is_err());
    }
}
