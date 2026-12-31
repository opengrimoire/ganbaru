use super::*;

pub(super) fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0; 33];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
    bytes[12..16].copy_from_slice(b"IHDR");
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    bytes
}

#[test]
fn project_icon_metadata_accepts_bounded_images() {
    assert_eq!(
        validate_project_icon_image(&png(4032, 3024)).unwrap().kind,
        ManagedImageKind::Png
    );
    assert!(validate_project_icon_image(&png(5000, 4000)).is_err());
}

#[test]
fn synced_project_icons_must_match_their_reference() {
    use ganbaru_sync::assets::AssetRef;
    use ganbaru_sync::manifest::vault::projects::ICON_CLASS;

    let root =
        std::env::temp_dir().join(format!("ganbaru-project-icon-check-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let bytes = png(64, 64);
    let icon = root.join("icon.png");
    fs::write(&icon, &bytes).unwrap();
    let reference = |content_type: &str| {
        AssetRef::new(
            &ICON_CLASS,
            hex_hash(&bytes),
            content_type.to_string(),
            bytes.len() as u32,
        )
        .unwrap()
    };
    assert_eq!(
        check_synced_project_icon(&reference("image/png"), &icon),
        Ok(())
    );
    assert!(check_synced_project_icon(&reference("image/webp"), &icon).is_err());
    let svg = root.join("icon.svg");
    fs::write(&svg, br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#).unwrap();
    assert!(check_synced_project_icon(&reference("image/png"), &svg).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn project_icon_metadata_rejects_unsupported_icon_images() {
    let expected = project_icon_unsupported_type_error();
    assert_eq!(
        validate_project_icon_image(b"GIF89amore").unwrap_err(),
        expected
    );
    assert_eq!(
        validate_project_icon_image(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#)
            .unwrap_err(),
        expected,
    );
    assert_eq!(
        validate_project_icon_image(b"not-image").unwrap_err(),
        expected
    );
}

#[test]
fn validate_project_icon_relative_path_rejects_escape_paths() {
    assert_eq!(
        validate_project_icon_relative_path("project-icons/abc.png").unwrap(),
        "abc.png",
    );
    assert!(validate_project_icon_relative_path("../abc.png").is_err());
    assert!(validate_project_icon_relative_path("project-icons/../abc.png").is_err());
    assert!(validate_project_icon_relative_path("project-icons/nested/abc.png").is_err());
    assert!(validate_project_icon_relative_path("project-icons/abc.gif").is_err());
    assert!(validate_project_icon_relative_path("project-icons/abc.svg").is_err());
    assert!(validate_project_icon_relative_path("project-icons/abc.txt").is_err());
}

#[test]
fn decode_project_icon_data_url_requires_base64_image() {
    let bytes = png(100, 50);
    let data_url = format!(
        "data:image/png;base64,{}",
        general_purpose::STANDARD.encode(&bytes)
    );
    assert!(decode_project_icon_data_url(&data_url).is_ok());
    assert!(decode_project_icon_data_url("data:text/plain;base64,SGk=").is_err());
    assert_eq!(
        decode_project_icon_data_url(&format!(
            "data:image/jpeg;base64,{}",
            general_purpose::STANDARD.encode(bytes)
        ))
        .unwrap_err(),
        "project icon data URL MIME type does not match its image contents"
    );
}

#[test]
fn project_icon_data_url_uses_sniffed_image_mime_type() {
    let bytes = png(100, 50);
    assert_eq!(
        project_icon_data_url(&bytes).unwrap(),
        format!(
            "data:image/png;base64,{}",
            general_purpose::STANDARD.encode(&bytes)
        ),
    );
}

#[test]
fn project_icon_size_limit_error_uses_human_units() {
    assert_eq!(
        project_icon_size_limit_error(),
        "project icon image exceeds the 3 MB limit",
    );
}

#[cfg(unix)]
#[test]
fn vault_project_icon_reads_refuse_symlinks_and_oversized_files() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-project-icon-read-{}-{}",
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
        .set_len(PROJECT_ICON_MAX_BYTES as u64 + 1)
        .unwrap();

    assert_eq!(
        read_file_capped(&link, FinalSymlink::Follow).unwrap(),
        png(64, 64)
    );
    assert_eq!(
        read_file_capped(&link, FinalSymlink::Refuse).unwrap_err(),
        "project icon image path must be a regular file"
    );
    assert!(
        read_file_capped(&oversized, FinalSymlink::Refuse)
            .unwrap_err()
            .contains("MB limit")
    );
    fs::remove_dir_all(&root).unwrap();
}
