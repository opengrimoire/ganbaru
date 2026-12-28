//! Artwork images read from files and carried as data URLs.

use base64::{Engine as _, engine::general_purpose};
use ganbaru_music_library::managed_artwork;
#[cfg(desktop)]
use std::fs;
use std::path::Path;

/// Writes image bytes as a base64 data URL.
pub fn image_data_url(content_type: &str, bytes: &[u8]) -> String {
    format!(
        "data:{content_type};base64,{}",
        general_purpose::STANDARD.encode(bytes)
    )
}

/// Decodes the base64 payload of an image data URL.
pub fn decode_image_data_url(data_url: &str) -> Result<Vec<u8>, String> {
    let (header, payload) = data_url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(|| "selected artwork is not an image".to_string())?;
    if !header.ends_with(";base64") {
        return Err("selected artwork is not an image".to_string());
    }
    general_purpose::STANDARD
        .decode(payload)
        .map_err(|error| format!("selected artwork could not be decoded: {error}"))
}

/// Reads managed artwork of the vault at `vault_root` as a data URL after checking that the file
/// matches the digest and type its reference names.
pub fn managed_artwork_data_url(vault_root: &Path, reference: &str) -> Result<String, String> {
    let artwork =
        managed_artwork::read_artwork(vault_root, reference).map_err(|error| error.to_string())?;
    Ok(image_data_url(&artwork.content_type, &artwork.bytes))
}

#[cfg(desktop)]
/// Reads at most `limit` bytes from one open handle, so a file that grows or is swapped after
/// authorization cannot force an unbounded read.
pub fn read_bounded_artwork(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|error| format!("failed to read artwork: {error}"))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("failed to read artwork: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "artwork file exceeds the {} MB display limit",
            limit / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn artwork_data_url_reads_at_most_the_limit_from_one_handle() {
        let directory = unique_temporary_dir("ganbaru-artwork-bound");
        fs::create_dir_all(&directory).unwrap();
        let fits = directory.join("fits.png");
        let grown = directory.join("grown.png");
        fs::write(&fits, [7_u8; 16]).unwrap();
        fs::write(&grown, [7_u8; 17]).unwrap();

        assert_eq!(read_bounded_artwork(&fits, 16).unwrap().len(), 16);
        assert!(read_bounded_artwork(&grown, 16).is_err());
        #[cfg(unix)]
        {
            let endless = directory.join("endless.png");
            std::os::unix::fs::symlink("/dev/zero", &endless).unwrap();
            assert!(read_bounded_artwork(&endless, 16).is_err());
        }
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn image_data_urls_decode_to_their_bytes_and_reject_other_text() {
        let url = image_data_url("image/png", &[1, 2, 3]);
        assert_eq!(url, "data:image/png;base64,AQID");
        assert_eq!(decode_image_data_url(&url).unwrap(), [1, 2, 3]);
        for rejected in ["AQID", "data:image/png,AQID", "data:image/png;base64,*"] {
            assert!(decode_image_data_url(rejected).is_err(), "{rejected}");
        }
    }

    fn unique_temporary_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("{name}-{nanos}"))
    }
}
