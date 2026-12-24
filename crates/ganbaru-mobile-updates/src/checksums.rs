//! Strict parsing of a release's `SHA256SUMS` manifest.
//!
//! The rules match the release scripts that write and check the manifest: one
//! `<64 lowercase hex digits> <space or *><name>` entry per line, an optional leading `./`, no
//! path that leaves the release directory, and no name listed twice, so the manifest can never
//! vouch for two different contents under one name.

use std::collections::BTreeMap;

/// Why a checksum manifest or lookup is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChecksumError {
    /// The manifest is not UTF-8 text.
    NotText,
    /// A line is not a `sha256sum` entry.
    MalformedLine { line: usize },
    /// An entry names a path outside the release directory.
    UnsafePath { line: usize },
    /// A name is listed more than once.
    DuplicateName { line: usize },
    /// The manifest does not list the requested file.
    Missing,
}

impl std::fmt::Display for ChecksumError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotText => formatter.write_str("the checksum manifest is not text"),
            Self::MalformedLine { line } => write!(formatter, "checksum line {line} is malformed"),
            Self::UnsafePath { line } => {
                write!(
                    formatter,
                    "checksum line {line} leaves the release directory"
                )
            }
            Self::DuplicateName { line } => {
                write!(formatter, "checksum line {line} repeats a file name")
            }
            Self::Missing => formatter.write_str("the checksum manifest does not list the APK"),
        }
    }
}

impl std::error::Error for ChecksumError {}

/// A parsed checksum manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecksumManifest {
    entries: BTreeMap<String, [u8; 32]>,
}

impl ChecksumManifest {
    /// Parse manifest bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, ChecksumError> {
        let text = std::str::from_utf8(bytes).map_err(|_| ChecksumError::NotText)?;
        let mut entries = BTreeMap::new();
        for (index, line) in text.split('\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            let line_number = index + 1;
            let (digest, name) =
                parse_line(line).ok_or(ChecksumError::MalformedLine { line: line_number })?;
            let name = name.strip_prefix("./").unwrap_or(name);
            if !safe_relative_name(name) {
                return Err(ChecksumError::UnsafePath { line: line_number });
            }
            if entries.insert(name.to_owned(), digest).is_some() {
                return Err(ChecksumError::DuplicateName { line: line_number });
            }
        }
        Ok(Self { entries })
    }

    /// The SHA-256 digest listed for exactly this file name.
    pub fn digest_for(&self, name: &str) -> Result<&[u8; 32], ChecksumError> {
        self.entries.get(name).ok_or(ChecksumError::Missing)
    }
}

fn parse_line(line: &str) -> Option<([u8; 32], &str)> {
    let (hex, rest) = line.split_at_checked(64)?;
    let name = rest
        .strip_prefix("  ")
        .or_else(|| rest.strip_prefix(" *"))?;
    if name.is_empty() {
        return None;
    }
    Some((decode_lowercase_hex(hex)?, name))
}

fn decode_lowercase_hex(hex: &str) -> Option<[u8; 32]> {
    let mut digest = [0_u8; 32];
    for (slot, pair) in digest.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        *slot = (hex_value(pair[0])? << 4) | hex_value(pair[1])?;
    }
    Some(digest)
}

fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

fn safe_relative_name(name: &str) -> bool {
    !name.starts_with('/') && !name.contains('\\') && !name.split('/').any(|part| part == "..")
}

/// Format a digest as lowercase hex.
pub fn to_hex(digest: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_MANIFEST: &[u8] = include_bytes!("../fixtures/release-SHA256SUMS");

    fn hex_line(byte: char, name: &str) -> String {
        format!("{}  {name}\n", byte.to_string().repeat(64))
    }

    #[test]
    fn finds_the_apk_digest_in_a_published_manifest() {
        let manifest = ChecksumManifest::parse(RELEASE_MANIFEST).unwrap();
        assert_eq!(
            to_hex(
                manifest
                    .digest_for("Ganbaru_0.1.13_android_universal.apk")
                    .unwrap()
            ),
            "874aa430b0d84fe8e40c63a30064122f370eae142202b4e81d19716199a1845a"
        );
        assert_eq!(
            manifest.digest_for("Ganbaru_0.1.12_android_universal.apk"),
            Err(ChecksumError::Missing)
        );
        assert_eq!(
            manifest.digest_for("ganbaru_0.1.13_android_universal.apk"),
            Err(ChecksumError::Missing)
        );
    }

    #[test]
    fn accepts_binary_markers_and_dot_slash_names() {
        let text = format!(
            "{}{}",
            hex_line('a', "./first.apk"),
            format_args!("{} *second.apk\n", "b".repeat(64))
        );
        let manifest = ChecksumManifest::parse(text.as_bytes()).unwrap();
        assert_eq!(manifest.digest_for("first.apk").unwrap(), &[0xaa; 32]);
        assert_eq!(manifest.digest_for("second.apk").unwrap(), &[0xbb; 32]);
    }

    #[test]
    fn rejects_malformed_lines() {
        for line in [
            format!("{} file\n", "a".repeat(64)),
            format!("{}  file\n", "A".repeat(64)),
            format!("{}  file\n", "a".repeat(63)),
            format!("{}  file\n", "g".repeat(64)),
            format!("{}  \n", "a".repeat(64)),
            format!("{}\tfile\n", "a".repeat(64)),
            "not a checksum\n".to_owned(),
        ] {
            assert_eq!(
                ChecksumManifest::parse(line.as_bytes()),
                Err(ChecksumError::MalformedLine { line: 1 }),
                "{line:?}"
            );
        }
        assert_eq!(
            ChecksumManifest::parse(&[0xff, 0xfe]),
            Err(ChecksumError::NotText)
        );
    }

    #[test]
    fn rejects_paths_outside_the_release_directory() {
        for name in ["/etc/passwd", "../outside.apk", "dir/../../x", "dir\\x.apk"] {
            assert_eq!(
                ChecksumManifest::parse(hex_line('a', name).as_bytes()),
                Err(ChecksumError::UnsafePath { line: 1 }),
                "{name}"
            );
        }
    }

    #[test]
    fn rejects_a_name_listed_twice() {
        let text = format!("{}{}", hex_line('a', "app.apk"), hex_line('b', "./app.apk"));
        assert_eq!(
            ChecksumManifest::parse(text.as_bytes()),
            Err(ChecksumError::DuplicateName { line: 2 })
        );
    }

    #[test]
    fn formats_lowercase_hex() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
