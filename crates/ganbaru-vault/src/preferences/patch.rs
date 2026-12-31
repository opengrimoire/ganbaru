//! One key-level change of the composed preference object, as the frontend sends it.

const MAX_CONFIG_PATCH_DEPTH: usize = 16;

const MAX_CONFIG_PATCH_SEGMENT_BYTES: usize = 128;

const MAX_CONFIG_PATCH_PATH_BYTES: usize = 1024;
const MAX_CONFIG_PATCH_COUNT: usize = 256;
const MAX_CONFIG_PATCH_BATCH_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultConfigPatch {
    pub path: Vec<String>,
    #[serde(default)]
    pub remove: bool,
    #[serde(default)]
    pub value: serde_json::Value,
}

/// Refuses a batch with too many patches or too many encoded bytes.
pub(super) fn validate_config_patch_batch(patches: &[VaultConfigPatch]) -> Result<(), String> {
    if patches.len() > MAX_CONFIG_PATCH_COUNT
        || serde_json::to_vec(patches)
            .map_err(|error| error.to_string())?
            .len()
            > MAX_CONFIG_PATCH_BATCH_BYTES
    {
        return Err("vault config patch batch is too large".to_string());
    }
    Ok(())
}

pub(super) fn validate_config_patch_path(path: &[String]) -> Result<(), String> {
    let total_bytes = path.iter().map(String::len).sum::<usize>();
    if path.is_empty()
        || path.len() > MAX_CONFIG_PATCH_DEPTH
        || total_bytes > MAX_CONFIG_PATCH_PATH_BYTES
        || path.iter().any(|segment| {
            segment.is_empty()
                || segment.len() > MAX_CONFIG_PATCH_SEGMENT_BYTES
                || matches!(segment.as_str(), "__proto__" | "prototype" | "constructor")
        })
    {
        return Err("vault config patch path is invalid".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_patch_paths_refuse_prototype_empty_and_oversized_segments() {
        let path = |segments: &[&str]| {
            segments
                .iter()
                .map(|segment| (*segment).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            validate_config_patch_path(&path(&["__proto__", "polluted"])).unwrap_err(),
            "vault config patch path is invalid"
        );
        let oversized = "a".repeat(MAX_CONFIG_PATCH_SEGMENT_BYTES + 1);
        for refused in [&[][..], &[""], &["profile", oversized.as_str()]] {
            assert!(validate_config_patch_path(&path(refused)).is_err());
        }
        for accepted in [
            &["profile", "displayName"][..],
            &["chat", "behavior", "sendKey"],
        ] {
            assert_eq!(validate_config_patch_path(&path(accepted)), Ok(()));
        }
    }

    #[test]
    fn a_batch_is_bounded_by_its_count_and_its_bytes() {
        let patch = |value: serde_json::Value| VaultConfigPatch {
            path: vec!["focus".to_string(), "workMinutes".to_string()],
            remove: false,
            value,
        };
        let batch = |count: usize| vec![patch(serde_json::json!(25)); count];
        assert_eq!(
            validate_config_patch_batch(&batch(MAX_CONFIG_PATCH_COUNT)),
            Ok(())
        );
        assert!(validate_config_patch_batch(&batch(MAX_CONFIG_PATCH_COUNT + 1)).is_err());
        let large = patch("x".repeat(MAX_CONFIG_PATCH_BATCH_BYTES).into());
        assert!(validate_config_patch_batch(&[large]).is_err());
    }
}
