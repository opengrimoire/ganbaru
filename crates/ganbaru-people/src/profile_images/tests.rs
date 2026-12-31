use super::*;
use ganbaru_image_metadata::ManagedImageKind;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0; 33];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
    bytes[12..16].copy_from_slice(b"IHDR");
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    bytes
}

#[test]
fn profile_image_metadata_accepts_bounded_images() {
    assert_eq!(
        validate_profile_image(&png(4032, 3024)).unwrap().kind,
        ManagedImageKind::Png
    );
    assert!(validate_profile_image(&png(5000, 4000)).is_err());
}

#[test]
fn profile_image_kind_rejects_unsafe_or_unknown_images() {
    assert!(validate_profile_image(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#).is_err());
    assert!(validate_profile_image(b"GIF89amore").is_err());
    assert!(validate_profile_image(b"not-image").is_err());
}

#[test]
fn profile_image_relative_path_stays_in_managed_directory() {
    assert_eq!(
        validate_profile_image_relative_path(
            "profile/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png"
        )
        .unwrap(),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png"
    );
    assert!(validate_profile_image_relative_path("../outside.png").is_err());
    assert!(validate_profile_image_relative_path("profile/../outside.png").is_err());
    assert!(validate_profile_image_relative_path("profile/nested/image.png").is_err());
    assert!(validate_profile_image_relative_path("profile/image.svg").is_err());
}

#[test]
fn saved_profile_image_is_recognized_from_the_vault_preferences() {
    let digest = "a".repeat(64);
    let saved = format!("{digest}.png");
    let view = serde_json::json!({
        "profile": { "image": { "path": format!("profile/{saved}"), "byteSize": 2048 } }
    });
    assert!(is_configured_profile_image(&view, &saved));
    assert!(is_configured_profile_image(
        &view,
        &saved.to_ascii_uppercase()
    ));
    assert!(!is_configured_profile_image(&view, "replaced.png"));

    for view in [
        serde_json::json!({}),
        serde_json::json!({ "profile": {} }),
        serde_json::json!({ "profile": { "image": null } }),
        serde_json::json!({ "profile": { "image": format!("profile/{saved}") } }),
        serde_json::json!({ "profile": { "image": { "path": format!("profile/{saved}") } } }),
        serde_json::json!({
            "profile": { "image": { "path": format!("../{saved}"), "byteSize": 2048 } }
        }),
    ] {
        assert!(!is_configured_profile_image(&view, &saved), "{view}");
    }
}

#[test]
fn profile_image_data_url_accepts_validated_content() {
    let bytes = png(64, 64);
    let data_url = format!(
        "data:image/png;base64,{}",
        general_purpose::STANDARD.encode(&bytes)
    );
    assert_eq!(decode_profile_image_data_url(&data_url).unwrap(), bytes);
}

#[test]
fn profile_image_data_url_rejects_mismatched_or_unbounded_content() {
    let jpeg_labeled_png = format!(
        "data:image/jpeg;base64,{}",
        general_purpose::STANDARD.encode(png(64, 64))
    );
    assert!(decode_profile_image_data_url(&jpeg_labeled_png).is_err());

    let oversized = format!(
        "data:image/png;base64,{}",
        "A".repeat(PROFILE_IMAGE_MAX_BYTES.div_ceil(3) * 4 + 1)
    );
    assert!(decode_profile_image_data_url(&oversized).is_err());
}

#[cfg(unix)]
#[test]
fn vault_profile_image_reads_refuse_symlinks_and_oversized_files() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-profile-read-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let picture = root.join("picture.png");
    fs::write(&picture, png(64, 64)).unwrap();
    let link = root.join("linked.png");
    std::os::unix::fs::symlink(&picture, &link).unwrap();
    let oversized = root.join("oversized.png");
    fs::File::create(&oversized)
        .unwrap()
        .set_len(PROFILE_IMAGE_MAX_BYTES as u64 + 1)
        .unwrap();

    assert_eq!(
        read_file_capped(&link, FinalSymlink::Follow).unwrap(),
        png(64, 64)
    );
    assert_eq!(
        read_file_capped(&link, FinalSymlink::Refuse).unwrap_err(),
        "profile image path must be a regular file"
    );
    assert!(
        read_file_capped(&oversized, FinalSymlink::Refuse)
            .unwrap_err()
            .contains("MB limit")
    );

    let bytes = png(64, 64);
    let reference = |content_type: &str| {
        AssetRef::new(
            &PROFILE_CLASS,
            content_hash(&bytes),
            content_type.to_string(),
            bytes.len() as u32,
        )
        .unwrap()
    };
    assert_eq!(
        check_synced_profile_image(&reference("image/png"), &picture),
        Ok(())
    );
    assert!(check_synced_profile_image(&reference("image/jpeg"), &picture).is_err());
    assert!(check_synced_profile_image(&reference("image/png"), &link).is_err());
    let svg = root.join("picture.svg");
    fs::write(&svg, br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#).unwrap();
    assert!(check_synced_profile_image(&reference("image/png"), &svg).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn saved_profile_images_name_a_value_sync_reads() {
    let asset = ProfileImageAsset {
        relative_path: format!("{PROFILE_IMAGE_DIR}/{}.png", "b".repeat(64)),
        byte_size: 2048,
    };
    let image = ProfileImage::from_json(&asset.preference_value()).unwrap();
    assert_eq!(image.byte_size, 2048);
    assert_eq!(image.content_type, "image/png");
}
