//! Release version parsing and precedence for the APK updater.

use std::cmp::Ordering;

/// The longest version string a release tag may carry.
const MAX_VERSION_LENGTH: usize = 64;

/// A release version in `MAJOR.MINOR.PATCH` form with an optional prerelease.
///
/// Build metadata is rejected because the version is part of the release tag and asset name,
/// which never carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseVersion {
    text: String,
    core: [u64; 3],
    prerelease: Vec<String>,
}

impl ReleaseVersion {
    /// Parse a release version such as `0.1.13` or `0.2.0-beta.1`.
    ///
    /// Returns `None` for anything else, including leading zeros in numeric fields, empty
    /// prerelease identifiers, and characters that cannot appear in a tag or file name.
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > MAX_VERSION_LENGTH {
            return None;
        }
        let (core_text, prerelease_text) = match text.split_once('-') {
            Some((core, prerelease)) => (core, Some(prerelease)),
            None => (text, None),
        };
        let mut fields = core_text.split('.');
        let mut core = [0_u64; 3];
        for slot in &mut core {
            *slot = parse_numeric_identifier(fields.next()?)?;
        }
        if fields.next().is_some() {
            return None;
        }
        let prerelease = match prerelease_text {
            None => Vec::new(),
            Some(value) => value
                .split('.')
                .map(|identifier| {
                    valid_prerelease_identifier(identifier).then(|| identifier.to_owned())
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Self {
            text: text.to_owned(),
            core,
            prerelease,
        })
    }

    /// The version exactly as it appears in release tags and asset names.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl PartialOrd for ReleaseVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ReleaseVersion {
    /// Semantic version precedence: core fields, then a release above its prereleases, then
    /// prerelease identifiers in order with numbers below text.
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => compare_prerelease(&self.prerelease, &other.prerelease),
            }
        })
    }
}

fn parse_numeric_identifier(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if value.len() > 1 && value.starts_with('0') {
        return None;
    }
    value.parse().ok()
}

fn valid_prerelease_identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !(value.len() > 1 && value.starts_with('0') && value.bytes().all(|b| b.is_ascii_digit()))
}

fn compare_prerelease(left: &[String], right: &[String]) -> Ordering {
    for (left, right) in left.iter().zip(right) {
        let ordering = match (left.parse::<u64>(), right.parse::<u64>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

#[cfg(test)]
mod tests {
    use super::ReleaseVersion;

    fn version(text: &str) -> ReleaseVersion {
        ReleaseVersion::parse(text).unwrap_or_else(|| panic!("{text} parses"))
    }

    #[test]
    fn accepts_release_and_prerelease_versions() {
        assert_eq!(version("0.1.13").as_str(), "0.1.13");
        assert_eq!(version("1.0.0-beta.2").as_str(), "1.0.0-beta.2");
        assert_eq!(version("1.0.0-rc-1").as_str(), "1.0.0-rc-1");
    }

    #[test]
    fn rejects_versions_that_cannot_name_a_release_asset() {
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.3-",
            "1.2.3-beta..1",
            "1.2.3-01",
            "1.2.3+build",
            "1.2.3/../x",
            "1.2.3-be ta",
            "v1.2.3",
            " 1.2.3",
            "99999999999999999999.0.0",
        ] {
            assert!(
                ReleaseVersion::parse(text).is_none(),
                "{text:?} is rejected"
            );
        }
        assert!(ReleaseVersion::parse(&format!("1.0.0-{}", "a".repeat(64))).is_none());
    }

    #[test]
    fn orders_by_semantic_version_precedence() {
        let ordered = [
            "0.1.9",
            "0.1.13",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.10.0",
        ];
        for pair in ordered.windows(2) {
            assert!(
                version(pair[0]) < version(pair[1]),
                "{} < {}",
                pair[0],
                pair[1]
            );
        }
        assert_eq!(
            version("2.0.0").cmp(&version("2.0.0")),
            std::cmp::Ordering::Equal
        );
    }
}
