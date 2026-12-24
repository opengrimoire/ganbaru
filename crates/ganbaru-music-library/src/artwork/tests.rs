use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// Temporary library folder that is removed when the test ends.
struct Library(PathBuf);

impl Library {
    /// Creates a library where image files hold an image signature and every other file is empty.
    fn new(name: &str, files: &[&str]) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let library = Self(std::env::temp_dir().join(format!("ganbaru-artwork-{name}-{nanos}")));
        fs::create_dir_all(&library.0).unwrap();
        for file in files {
            let path = library.0.join(file);
            let content = if is_supported_image_path(&path) {
                PNG_HEADER
            } else {
                &[]
            };
            library.write(file, content);
        }
        library
    }

    fn write(&self, file: &str, content: &[u8]) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Cover found for `track` as a path relative to the library.
    fn cover(&self, track: &str) -> Option<String> {
        find_track_artwork(
            &self.0.join(track),
            &self.0,
            &mut ArtworkFolderCache::default(),
        )
        .map(|path| {
            path.strip_prefix(&self.0)
                .unwrap()
                .to_str()
                .unwrap()
                .to_string()
        })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn flac_with_cover() -> Vec<u8> {
    let mut block = 3_u32.to_be_bytes().to_vec();
    block.extend([0; 24]);
    block.extend(u32::try_from(PNG_HEADER.len()).unwrap().to_be_bytes());
    block.extend(PNG_HEADER);
    let mut file = b"fLaC\x86".to_vec();
    file.extend(&u32::try_from(block.len()).unwrap().to_be_bytes()[1..]);
    file.extend(block);
    file
}

#[test]
fn artwork_name_rank_orders_covers_before_other_images() {
    let ranks = [
        "01 Song.jpg",
        "cover.jpg",
        "Folder.png",
        "FRONT.png",
        "AlbumArt.jpg",
        "01 Song (art).jpg",
        "Case Front.jpg",
        "Booklet Front & Back.jpg",
        "album photo.jpg",
        "AlbumArtSmall.jpg",
        "random.png",
        "coverBack.jpg",
    ]
    .map(|name| artwork_name_rank(Path::new(name), "01song", true));
    assert!(ranks.is_sorted(), "{ranks:?}");
    assert_eq!(ranks.iter().filter(|(_, unnamed)| *unnamed).count(), 2);
}

#[test]
fn named_cover_of_the_album_wins_over_a_page_in_the_disc_folder() {
    let library = Library::new(
        "parent",
        &[
            "Made in Abyss/CD 1/01 - Made in Abyss.mp3",
            "Made in Abyss/CD 1/booklet-page.jpg",
            "Made in Abyss/01-MIA-FRONT.jpg",
        ],
    );
    assert_eq!(
        library
            .cover("Made in Abyss/CD 1/01 - Made in Abyss.mp3")
            .as_deref(),
        Some("Made in Abyss/01-MIA-FRONT.jpg")
    );
}

#[test]
fn closest_named_cover_wins_over_a_better_name_further_up() {
    let library = Library::new(
        "closest",
        &[
            "Series/cover.jpg",
            "Series/Album/front.jpg",
            "Series/Album/a.mp3",
        ],
    );
    assert_eq!(
        library.cover("Series/Album/a.mp3").as_deref(),
        Some("Series/Album/front.jpg")
    );
}

#[test]
fn image_named_after_the_track_wins_and_is_not_used_for_others() {
    let library = Library::new(
        "per-track",
        &[
            "01 - Discovery.mp3",
            "01 - Discovery.jpg",
            "02 - Focus.mp3",
            "02 - Focus.jpg",
            "03 - Rest.mp3",
        ],
    );
    assert_eq!(
        library.cover("02 - Focus.mp3").as_deref(),
        Some("02 - Focus.jpg")
    );
    assert_eq!(library.cover("03 - Rest.mp3"), None);
}

#[test]
fn scans_folder_supplies_the_cover_whatever_its_case_and_page_names() {
    let library = Library::new(
        "scans",
        &[
            "Album 1/02.flac",
            "Album 1/Scans/02.jpg",
            "Album 1/Scans/10.jpg",
            "Album 1/Scans/1.jpg",
            "Album 2/01.flac",
            "Album 2/BOOKLET/Booklet Front & Back.jpg",
            "Album 2/BOOKLET/Case Front.jpg",
            "Album 3/CD1/01.flac",
            "Album 3/Album Art/back.jpg",
            "Album 3/Album Art/page.jpg",
        ],
    );
    assert_eq!(
        library.cover("Album 1/02.flac").as_deref(),
        Some("Album 1/Scans/1.jpg"),
        "a track number must not select a scan page"
    );
    assert_eq!(
        library.cover("Album 2/01.flac").as_deref(),
        Some("Album 2/BOOKLET/Case Front.jpg")
    );
    assert_eq!(
        library.cover("Album 3/CD1/01.flac").as_deref(),
        Some("Album 3/Album Art/page.jpg")
    );
}

#[test]
fn oversized_scan_does_not_hide_a_usable_cover() {
    let library = Library::new("oversized", &["a.flac", "cover.png", "folder.png"]);
    fs::OpenOptions::new()
        .write(true)
        .open(library.0.join("cover.png"))
        .unwrap()
        .set_len(MAX_ARTWORK_IMAGE_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(library.cover("a.flac").as_deref(), Some("folder.png"));
}

#[test]
fn cover_embedded_in_another_format_of_the_album_is_used() {
    let library = Library::new(
        "formats",
        &["Game/01 Sky.mp3", "Game/02 Sea.mp3", "Game/MP3/01 Sky.mp3"],
    );
    library.write("Game/FLAC/01 Sky.flac", &flac_with_cover());
    for track in ["Game/01 Sky.mp3", "Game/MP3/01 Sky.mp3"] {
        assert_eq!(
            library.cover(track).as_deref(),
            Some("Game/FLAC/01 Sky.flac")
        );
    }
    assert_eq!(library.cover("Game/02 Sea.mp3"), None);

    let cover = read_artwork_file(&library.0.join("Game/FLAC/01 Sky.flac")).unwrap();
    assert_eq!(cover.content_type, "image/png");
    assert_eq!(cover.bytes, PNG_HEADER);
    assert!(read_artwork_file(&library.0.join("Game/01 Sky.mp3")).is_err());

    library.write("Game/cover.png", PNG_HEADER);
    assert_eq!(
        library.cover("Game/01 Sky.mp3").as_deref(),
        Some("Game/cover.png")
    );
}

#[test]
fn lookup_stays_inside_the_library() {
    let library = Library::new("bounded", &["cover.jpg", "FLAC/a.mp3"]);
    library.write("a.flac", &flac_with_cover());
    let root = library.0.join("FLAC");
    assert_eq!(
        find_track_artwork(
            &root.join("a.mp3"),
            &root,
            &mut ArtworkFolderCache::default()
        ),
        None
    );
}

#[cfg(unix)]
#[test]
fn artwork_lookup_follows_links_but_only_to_images() {
    use std::os::unix::fs::symlink;
    let library = Library::new("links", &["library/album/song.mp3", "nas/covers/front.png"]);
    let base = &library.0;
    let root = base.join("library");
    let album = root.join("album");
    let shared = base.join("nas/covers");
    let find = || {
        find_track_artwork(
            &album.join("song.mp3"),
            &root,
            &mut ArtworkFolderCache::default(),
        )
    };
    fs::write(base.join("secret.txt"), b"not an image").unwrap();
    symlink(base.join("secret.txt"), album.join("cover.jpg")).unwrap();
    fs::write(album.join("folder.jpg"), b"renamed text").unwrap();
    symlink(&shared, album.join("artwork")).unwrap();
    symlink(&album, album.join("scans")).unwrap();
    assert_eq!(find(), Some(album.join("artwork/front.png")));

    symlink(shared.join("front.png"), album.join("song.png")).unwrap();
    assert_eq!(find(), Some(album.join("song.png")));
}

#[test]
fn image_signature_accepts_supported_formats_only() {
    assert_eq!(sniff_image_content_type(PNG_HEADER), Some("image/png"));
    assert_eq!(
        sniff_image_content_type(b"\0\0\0\x1cftypavif"),
        Some("image/avif")
    );
    assert_eq!(sniff_image_content_type(b"\0\0\0\x1cftypM4A "), None);
    assert_eq!(sniff_image_content_type(b"-----BEGIN"), None);
}
