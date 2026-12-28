use super::*;

#[test]
fn read_text_file_capped_rejects_relative_paths() {
    let err = read_text_file_capped(Path::new("relative/path.txt"), 1024, "test").unwrap_err();
    assert_eq!(err, "path must be absolute");
}

#[test]
fn read_text_file_capped_returns_file_contents_for_absolute_path() {
    let path = std::env::temp_dir().join(format!(
        "ganbaru-atomic-files-read-{}.txt",
        std::process::id()
    ));
    fs::write(&path, "hello vault").expect("seed file");
    let result = read_text_file_capped(&path, 1024, "test");
    let _ = fs::remove_file(&path);
    assert_eq!(result.unwrap(), "hello vault");
}

#[test]
fn read_utf8_capped_enforces_the_limit_while_streaming() {
    let mut reader = std::io::Cursor::new(b"12345");
    let error = read_utf8_capped(&mut reader, 4, "theme import").unwrap_err();
    assert_eq!(error, "theme import exceeds the limit of 4 bytes");
}
