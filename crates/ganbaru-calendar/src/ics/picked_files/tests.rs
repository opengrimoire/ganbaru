use super::*;
use std::io::Write;
use std::path::PathBuf;

fn unique_path(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after the epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "ganbaru-ics-{}-{unique}-{name}",
        std::process::id()
    ))
}

fn file(name: &str) -> IcsFile {
    IcsFile {
        name: name.to_string(),
        contents: String::new(),
    }
}

#[test]
fn a_picked_file_can_be_taken_once_until_the_next_pick() {
    let picked = PickedIcsFiles::default();
    picked.replace(vec![file("one.ics"), file("two.ics")]);
    let (taken, kind) = picked.take(1).unwrap();
    assert_eq!(taken.name, "two.ics");
    assert_eq!(kind, IcsSourceKind::ArchiveEntry);
    assert!(picked.take(1).is_err());
    assert!(picked.take(2).is_err());
    assert_eq!(picked.take(0).unwrap().1, IcsSourceKind::ArchiveEntry);

    picked.replace(vec![file("alone.ics")]);
    assert_eq!(picked.take(0).unwrap().1, IcsSourceKind::File);
    picked.clear();
    assert!(picked.take(0).is_err());
}

#[test]
fn read_plain_ics_entry_rejects_wrong_extensions() {
    let path = unique_path("calendar.txt");
    fs::write(&path, "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").expect("seed file");
    let result = read_plain_ics_entry_from_path(&path);
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(
        err.contains("ICS import file must use one of: ics"),
        "unexpected error: {err}"
    );
}

#[test]
fn read_plain_ics_entry_rejects_oversized_files() {
    let path = unique_path("oversized.ics");
    let file = fs::File::create(&path).expect("create file");
    file.set_len(ICS_PLAIN_MAX_BYTES + 1)
        .expect("set oversized length");
    let result = read_plain_ics_entry_from_path(&path);
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(
        err.contains("exceeding the limit"),
        "unexpected error: {err}"
    );
}

/// Build a zip file at `path` containing the given `(name, contents)`
/// pairs. Uses the Stored compression method so the test does not depend
/// on the deflate path being exercised correctly.
fn write_zip(path: &PathBuf, entries: &[(&str, &[u8])]) {
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;
    use zip::write::ZipWriter;

    let file = fs::File::create(path).expect("create zip file");
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start_file");
        writer.write_all(data).expect("write entry");
    }
    writer.finish().expect("finish zip");
}

#[test]
fn read_ics_zip_entries_rejects_relative_paths() {
    let err = read_ics_zip_entries_from_path(Path::new("relative/path.zip")).unwrap_err();
    assert_eq!(err, "path must be absolute");
}

#[test]
fn read_ics_zip_entries_rejects_wrong_extensions() {
    let path = unique_path("archive.txt");
    fs::write(&path, b"this is not a zip archive").expect("seed file");
    let result = read_ics_zip_entries_from_path(&path);
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(
        err.contains("ICS zip import file must use one of: zip"),
        "unexpected error: {err}"
    );
}

#[test]
fn read_ics_zip_entries_rejects_non_zip_files() {
    let path = unique_path("not-a-zip.zip");
    fs::write(&path, b"this is not a zip archive").expect("seed file");
    let result = read_ics_zip_entries_from_path(&path);
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(
        err.starts_with("not a valid zip archive"),
        "expected not-a-zip error, got: {err}"
    );
}

#[test]
fn read_ics_zip_entries_returns_only_ics_entries() {
    let path = unique_path("mixed.zip");
    let ics_a = b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";
    let ics_b = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
    write_zip(
        &path,
        &[
            ("calendar.ics", ics_a),
            ("readme.txt", b"ignore me"),
            ("nested/holidays.ICS", ics_b),
            ("__MACOSX/.DS_Store", b"junk"),
        ],
    );

    let result = read_ics_zip_entries_from_path(&path);
    let _ = fs::remove_file(&path);
    let entries = result.expect("should succeed");
    assert_eq!(entries.len(), 2, "should keep only the .ics entries");

    // Names are basenames, not full archive paths.
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"calendar.ics"), "got names: {names:?}");
    assert!(names.contains(&"holidays.ICS"), "got names: {names:?}");

    let calendar = entries.iter().find(|e| e.name == "calendar.ics").unwrap();
    assert_eq!(calendar.contents.as_bytes(), ics_a);
}

#[test]
fn read_ics_zip_entries_returns_empty_when_no_ics_present() {
    let path = unique_path("no-ics.zip");
    write_zip(&path, &[("readme.txt", b"hello"), ("notes.md", b"# title")]);
    let result = read_ics_zip_entries_from_path(&path);
    let _ = fs::remove_file(&path);
    assert!(result.unwrap().is_empty());
}

/// Rewrites every local and central directory uncompressed size to zero so
/// declared sizes stop matching the decompressed bytes.
fn zero_declared_sizes(path: &Path) {
    const LOCAL_HEADER: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
    const CENTRAL_HEADER: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
    const LOCAL_SIZE_OFFSET: usize = 22;
    const CENTRAL_SIZE_OFFSET: usize = 24;
    let mut bytes = fs::read(path).expect("read zip");
    let mut patched = 0;
    for index in 0..bytes.len().saturating_sub(4) {
        let header = &bytes[index..index + 4];
        let offset = if header == LOCAL_HEADER {
            LOCAL_SIZE_OFFSET
        } else if header == CENTRAL_HEADER {
            CENTRAL_SIZE_OFFSET
        } else {
            continue;
        };
        bytes[index + offset..index + offset + 4].fill(0);
        patched += 1;
    }
    assert!(patched >= 2, "expected zip headers to patch");
    fs::write(path, bytes).expect("write patched zip");
}

#[test]
fn read_ics_zip_entries_rejects_archives_over_the_aggregate_limit() {
    let path = unique_path("aggregate.zip");
    let calendar = vec![b'A'; 800];
    write_zip(
        &path,
        &[
            ("one.ics", calendar.as_slice()),
            ("two.ics", calendar.as_slice()),
            ("three.ics", calendar.as_slice()),
        ],
    );
    let limits = IcsZipLimits {
        max_entries: 16,
        max_entry_bytes: 1_000,
        max_total_bytes: 1_500,
    };
    let result = read_ics_zip_entries_with_limits(&path, limits);
    let generous = read_ics_zip_entries_with_limits(
        &path,
        IcsZipLimits {
            max_total_bytes: 10_000,
            ..limits
        },
    );
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(
        err.contains("total uncompressed size exceeds the limit of 1500 bytes"),
        "unexpected error: {err}"
    );
    let entries = generous.expect("sizes within the limits must import");
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry.contents.len() == 800));
}

#[test]
fn read_ics_zip_entries_rejects_entries_larger_than_their_declared_size() {
    let path = unique_path("lying-entry.zip");
    let big = vec![b'A'; 2_000];
    write_zip(&path, &[("big.ics", big.as_slice())]);
    zero_declared_sizes(&path);
    let result = read_ics_zip_entries_with_limits(
        &path,
        IcsZipLimits {
            max_entries: 16,
            max_entry_bytes: 1_000,
            max_total_bytes: 10_000,
        },
    );
    let _ = fs::remove_file(&path);
    let err = result.unwrap_err();
    assert!(err.contains("big.ics"), "unexpected error: {err}");
}
