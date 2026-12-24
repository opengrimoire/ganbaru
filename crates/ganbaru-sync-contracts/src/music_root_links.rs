//! Keys of Music root device links.
//!
//! Sync admission and the Music library both read these, so a link one replica writes is a link
//! every replica accepts.

use crate::{DerivedKeyError, RowKey, derived_key, device_owner_tag};

/// Prefix of the derived part of a root device link key, over the device and root.
pub const ROOT_LINK_KEY_PREFIX: &str = "music-root-link";
/// What a root device link key starts with: [`ROOT_LINK_KEY_PREFIX`] and its separator,
/// followed by the owner tag of the device, `:`, and the digest of the derived key.
pub const ROOT_LINK_OWNER_PREFIX: &str = "music-root-link:";

/// The replicated key of whether `device_id` links a folder to `root_id`: the owner tag of the
/// device, which lets every replica refuse a link written by another device, followed by the
/// digest derived from both values.
pub fn root_link_key(device_id: &str, root_id: &str) -> Result<RowKey, DerivedKeyError> {
    let derived = derived_key(ROOT_LINK_KEY_PREFIX, &[device_id, root_id])?;
    let digest = derived
        .as_str()
        .strip_prefix(ROOT_LINK_OWNER_PREFIX)
        .ok_or(DerivedKeyError::Prefix)?;
    RowKey::new(format!(
        "{ROOT_LINK_OWNER_PREFIX}{tag}:{digest}",
        tag = device_owner_tag(device_id)
    ))
    .map_err(|_| DerivedKeyError::Prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_link_key_names_the_device_owner_tag() {
        let key = root_link_key("device-a", "root-1").expect("valid key");
        let tag = device_owner_tag("device-a");
        assert!(
            key.as_str()
                .starts_with(&format!("{ROOT_LINK_OWNER_PREFIX}{tag}:"))
        );
        assert_ne!(key, root_link_key("device-b", "root-1").expect("valid key"));
        assert_ne!(key, root_link_key("device-a", "root-2").expect("valid key"));
        assert_eq!(key, root_link_key("device-a", "root-1").expect("valid key"));
    }
}
