//! The managed image file of the local person's profile: what may be saved, read, and deleted.

use base64::{Engine as _, engine::general_purpose};
use ganbaru_atomic_files::{FinalSymlink, read_regular_file_capped};
use ganbaru_image_metadata::{
    ManagedImageDimensionError, ManagedImageMetadata, ManagedImageMetadataError,
    parse_managed_image_metadata, validate_managed_image_dimensions,
};
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::domains::preferences::{
    MAX_PROFILE_IMAGE_BYTES, PROFILE_IMAGE_PATH_FIELD, PROFILE_IMAGE_SIZE_FIELD, ProfileImage,
};
use ganbaru_sync::manifest::vault::preferences::PROFILE_CLASS;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::preferences::Preferences;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Component, Path},
};

const PROFILE_IMAGE_MAX_BYTES: usize = MAX_PROFILE_IMAGE_BYTES as usize;
const PROFILE_IMAGE_MAX_DISPLAY_MEGABYTES: usize = PROFILE_IMAGE_MAX_BYTES / (1024 * 1024);
const PROFILE_IMAGE_DIR: &str = PROFILE_CLASS.name;
/// File extensions a profile image may have.
pub const PROFILE_IMAGE_ALLOWED_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
const PROFILE_CONFIG_KEY: &str = "profile";
const PROFILE_IMAGE_CONFIG_KEY: &str = "image";

/// A saved profile image, named by its path under the vault `assets` folder.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileImageAsset {
    pub relative_path: String,
    /// Exact file size, which the `profile.image` preference records for sync.
    pub byte_size: u32,
}

fn validate_profile_image_relative_path(relative_path: &str) -> Result<&str, String> {
    let relative_path = relative_path.trim();
    let prefix = format!("{PROFILE_IMAGE_DIR}/");
    let file_name = relative_path
        .strip_prefix(&prefix)
        .ok_or_else(|| "profile image path must stay under profile".to_string())?;
    if file_name.is_empty() {
        return Err("profile image path is missing a file name".to_string());
    }
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
        return Err("profile image path cannot contain nested or parent paths".to_string());
    }
    let path = Path::new(file_name);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("profile image path cannot contain nested or parent paths".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !PROFILE_IMAGE_ALLOWED_EXTENSIONS
        .iter()
        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    {
        return Err(profile_image_unsupported_type_error());
    }
    Ok(file_name)
}

fn profile_image_unsupported_type_error() -> String {
    "Use PNG, JPG, or WebP. SVG is blocked for security because it can contain interactive or external content.".to_string()
}

fn ensure_profile_image_size(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("profile image is empty".to_string());
    }
    if bytes.len() > PROFILE_IMAGE_MAX_BYTES {
        return Err(profile_image_too_large_error());
    }
    Ok(())
}

fn profile_image_metadata_error(error: ManagedImageMetadataError) -> String {
    match error {
        ManagedImageMetadataError::UnsupportedFormat => profile_image_unsupported_type_error(),
        ManagedImageMetadataError::MalformedHeader(reason) => {
            format!("profile image header is malformed: {reason}")
        }
    }
}

fn profile_image_dimension_error(error: ManagedImageDimensionError) -> String {
    format!("profile image {error}")
}

fn validate_profile_image(bytes: &[u8]) -> Result<ManagedImageMetadata, String> {
    let metadata = parse_managed_image_metadata(bytes).map_err(profile_image_metadata_error)?;
    validate_managed_image_dimensions(metadata).map_err(profile_image_dimension_error)?;
    Ok(metadata)
}

fn read_file_capped(path: &Path, final_symlink: FinalSymlink) -> Result<Vec<u8>, String> {
    let bytes = read_regular_file_capped(path, PROFILE_IMAGE_MAX_BYTES as u64, final_symlink)
        .map_err(|error| match error.kind() {
            io::ErrorKind::FileTooLarge => profile_image_too_large_error(),
            io::ErrorKind::InvalidInput => "profile image path must be a regular file".to_string(),
            _ => format!("read profile image: {error}"),
        })?;
    ensure_profile_image_size(&bytes)?;
    Ok(bytes)
}

fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn write_binary_file_atomically(
    vault_root: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    ganbaru_atomic_files::write_file_atomically_within(
        vault_root,
        path,
        bytes,
        ganbaru_atomic_files::FileAccess::Default,
    )
    .map_err(|error| format!("save profile image: {error}"))
}

/// The bytes of an image file the person picked, which may be a link to the image.
pub fn read_picked_image(path: &Path) -> Result<Vec<u8>, String> {
    read_file_capped(path, FinalSymlink::Follow)
}

/// The data URL of the saved profile image `relative_path` names.
pub fn read_image_data_url(vault: &VaultAccess, relative_path: &str) -> Result<String, String> {
    let file_name = validate_profile_image_relative_path(relative_path)?;
    let path = PROFILE_CLASS
        .directory(&vault.vault_path()?)
        .join(file_name);
    let bytes = read_file_capped(&path, FinalSymlink::Refuse)?;
    let kind = validate_profile_image(&bytes)?.kind;
    Ok(format!(
        "data:{};base64,{}",
        kind.mime_type(),
        general_purpose::STANDARD.encode(bytes)
    ))
}

/// Checks the bytes of a profile image and saves them in the vault.
pub fn save_image(vault: &VaultAccess, bytes: &[u8]) -> Result<ProfileImageAsset, String> {
    ensure_profile_image_size(bytes)?;
    let kind = validate_profile_image(bytes)?.kind;
    let file_name = format!("{}.{}", content_hash(bytes), kind.extension());
    let asset = ProfileImageAsset {
        relative_path: format!("{PROFILE_IMAGE_DIR}/{file_name}"),
        byte_size: u32::try_from(bytes.len()).map_err(|_| profile_image_too_large_error())?,
    };
    if ProfileImage::from_json(&asset.preference_value()).is_none() {
        return Err(profile_image_unsupported_type_error());
    }
    let vault_root = vault.writable_vault_path()?;
    let path = PROFILE_CLASS.directory(&vault_root).join(file_name);
    if !ganbaru_atomic_files::is_regular_file(&path) {
        write_binary_file_atomically(&vault_root, &path, bytes)?;
    }
    Ok(asset)
}

impl ProfileImageAsset {
    /// The `profile.image` preference value that names this file.
    fn preference_value(&self) -> serde_json::Value {
        serde_json::json!({
            PROFILE_IMAGE_PATH_FIELD: self.relative_path,
            PROFILE_IMAGE_SIZE_FIELD: self.byte_size,
        })
    }
}

fn profile_image_too_large_error() -> String {
    format!("profile image exceeds the {PROFILE_IMAGE_MAX_DISPLAY_MEGABYTES} MB limit")
}

/// Checks a profile picture that sync received, given the file that holds its bytes after their
/// size and digest matched the reference: the bytes must be a supported image within the limits,
/// of the content type the reference names. Sync registers it as the check of [`PROFILE_CLASS`].
pub fn check_synced_profile_image(asset: &AssetRef, path: &Path) -> Result<(), String> {
    let bytes = read_file_capped(path, FinalSymlink::Refuse)?;
    let kind = validate_profile_image(&bytes)?.kind;
    if kind.mime_type() != asset.content_type() {
        return Err(format!(
            "the bytes are {} but the reference names {}",
            kind.mime_type(),
            asset.content_type()
        ));
    }
    Ok(())
}

/// The image bytes of a base64 data URL whose type matches its contents.
pub fn decode_profile_image_data_url(data_url: &str) -> Result<Vec<u8>, String> {
    let encoded_max_bytes = PROFILE_IMAGE_MAX_BYTES.div_ceil(3) * 4;
    let (metadata, encoded) = data_url
        .split_once(',')
        .ok_or_else(|| "profile image must be a base64 data URL".to_string())?;
    let mime_type = metadata
        .strip_prefix("data:")
        .and_then(|value| value.strip_suffix(";base64"))
        .ok_or_else(|| "profile image must be a base64 data URL".to_string())?;
    if !matches!(mime_type, "image/png" | "image/jpeg" | "image/webp") {
        return Err(profile_image_unsupported_type_error());
    }
    if encoded.len() > encoded_max_bytes {
        return Err(format!(
            "profile image exceeds the {PROFILE_IMAGE_MAX_DISPLAY_MEGABYTES} MB limit"
        ));
    }
    let bytes = general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("decode profile image: {error}"))?;
    ensure_profile_image_size(&bytes)?;
    let kind = validate_profile_image(&bytes)?.kind;
    if kind.mime_type() != mime_type {
        return Err("profile image MIME type does not match its content".to_string());
    }
    Ok(bytes)
}

/// Whether a vault configuration document names the profile image file `file_name` as the
/// saved picture. Names compare without case because Windows and macOS volumes usually
/// resolve them that way.
fn is_configured_profile_image(view: &serde_json::Value, file_name: &str) -> bool {
    let configured = view
        .get(PROFILE_CONFIG_KEY)
        .and_then(|profile| profile.get(PROFILE_IMAGE_CONFIG_KEY))
        .filter(|image| ProfileImage::from_json(image).is_some())
        .and_then(|image| image.get(PROFILE_IMAGE_PATH_FIELD))
        .and_then(serde_json::Value::as_str)
        .and_then(|path| validate_profile_image_relative_path(path).ok());
    configured.is_some_and(|configured| configured.eq_ignore_ascii_case(file_name))
}

/// Deletes a replaced or discarded profile image. The image the vault preferences still name is
/// refused, so a caller can delete only pictures the profile no longer uses.
pub async fn delete_image(
    vault: &VaultAccess,
    preferences: &Preferences,
    relative_path: &str,
) -> Result<(), String> {
    let vault_root = vault.writable_vault_path()?;
    let file_name = validate_profile_image_relative_path(relative_path)?;
    let view = preferences.effective_view().await?;
    if is_configured_profile_image(&view, file_name) {
        return Err("the saved profile image cannot be deleted".to_string());
    }
    let path = PROFILE_CLASS.directory(&vault_root).join(file_name);
    if path.exists() {
        fs::remove_file(path).map_err(|error| format!("delete profile image: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
