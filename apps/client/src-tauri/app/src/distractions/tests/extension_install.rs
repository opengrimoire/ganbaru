use super::super::extension_install::*;
use super::*;

const SOURCE_FOLDER: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../extensions/chromium"
);

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "ganbaru-extension-install-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn every_extension_source_file_is_bundled() {
    fn collect(root: &Path, folder: &Path, names: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, names);
                continue;
            }
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            names.push(name.replace('\\', "/"));
        }
    }
    let root = Path::new(SOURCE_FOLDER);
    let mut sources = Vec::new();
    collect(root, root, &mut sources);
    sources.retain(|name| name != "README.md" && !name.ends_with(".test.js"));
    sources.sort();
    let mut bundled: Vec<_> = EXTENSION_FILES
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    bundled.sort();
    assert_eq!(bundled, sources);
}

#[test]
fn each_build_pins_its_own_extension_id() {
    assert_eq!(
        extension_id(APP_TARGET.public_key).unwrap(),
        "knedbleojadjajmfenhcdfhhlfglppnd"
    );
    assert_eq!(
        extension_id(DEVELOPMENT_TARGET.public_key).unwrap(),
        "laodoogjaaaeogkicbmeefnjhhcgkpeo"
    );
    assert_eq!(target_for("org.opengrimoire.ganbaru").name, "Ganbaru");
    assert_eq!(
        target_for("org.opengrimoire.ganbaru.dev").name,
        "Ganbaru Dev"
    );
}

#[test]
fn the_written_extension_carries_its_key_and_host() {
    let folder = scratch("write");
    write_extension(&DEVELOPMENT_TARGET, &folder).unwrap();

    let manifest = read_json(&folder.join("manifest.json"));
    assert_eq!(manifest["key"], DEVELOPMENT_TARGET.public_key);
    assert_eq!(manifest["name"], "Ganbaru Dev");
    assert_eq!(manifest["background"]["service_worker"], "background.js");
    assert_eq!(
        std::fs::read_to_string(folder.join("host-config.js")).unwrap(),
        "export const HOST_NAME = \"org.opengrimoire.ganbaru.distractions_dev\";\n"
    );
    assert!(folder.join("icons/icon-128.png").is_file());

    std::fs::write(folder.join("popup.js"), "outdated").unwrap();
    write_extension(&DEVELOPMENT_TARGET, &folder).unwrap();
    assert_ne!(std::fs::read(folder.join("popup.js")).unwrap(), b"outdated");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn only_browsers_that_have_run_are_found() {
    let base = scratch("browsers");
    let ran = base.join(BROWSERS[2].profile_folder);
    std::fs::create_dir_all(&ran).unwrap();
    std::fs::write(ran.join("Local State"), "{}").unwrap();
    // Another program registering its own host leaves a folder without a browser.
    std::fs::create_dir_all(
        base.join(BROWSERS[0].profile_folder)
            .join("NativeMessagingHosts"),
    )
    .unwrap();

    let names: Vec<_> = installed_browsers(&base)
        .iter()
        .map(|browser| browser.name)
        .collect();
    assert_eq!(names, ["Brave"]);
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn registration_keeps_the_extensions_already_allowed() {
    let pinned = format!(
        "chrome-extension://{}/",
        extension_id(APP_TARGET.public_key).unwrap()
    );
    let checkout = format!("chrome-extension://{}/", "a".repeat(32));
    let existing = serde_json::json!({
        "allowed_origins": [checkout, pinned, "https://example.com/", "chrome-extension://*/", 7],
    });
    let manifest: Value = serde_json::from_slice(
        &host_manifest(
            &APP_TARGET,
            Path::new("/data/launch-host.sh"),
            Some(&serde_json::to_vec(&existing).unwrap()),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        manifest["allowed_origins"],
        serde_json::json!([pinned, checkout])
    );
    assert_eq!(manifest["path"], "/data/launch-host.sh");

    let replaced = host_manifest(&APP_TARGET, Path::new("/data/host"), Some(b"not json")).unwrap();
    let replaced: Value = serde_json::from_slice(&replaced).unwrap();
    assert_eq!(replaced["allowed_origins"], serde_json::json!([pinned]));
}

#[test]
fn a_new_host_version_replaces_the_earlier_copy() {
    let folder = scratch("copy");
    let source = folder.join("source");
    let copies = folder.join("host");
    std::fs::write(&source, "first").unwrap();
    let first = copy_host(&source, &copies).unwrap();
    assert_eq!(copy_host(&source, &copies).unwrap(), first);
    std::fs::write(&source, "second").unwrap();
    let second = copy_host(&source, &copies).unwrap();
    assert_ne!(first, second);
    assert!(!first.exists());
    assert_eq!(std::fs::read(&second).unwrap(), b"second");
    std::fs::remove_dir_all(folder).unwrap();
}

#[cfg(unix)]
#[test]
fn the_launcher_binds_the_host_to_this_build_under_any_path() {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = scratch("launcher");
    let host = folder.join("it's a host");
    std::fs::write(
        &host,
        "#!/bin/sh\nprintf '%s|%s|%s' \"$GANBARU_CONFIG_DIR\" \"$GANBARU_NATIVE_HOST_NAME\" \"$1\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o755)).unwrap();
    let contents =
        launcher_contents(&APP_TARGET, &host, Path::new("/home/o'neil/$HOME config")).unwrap();
    let launcher = folder.join("launch.sh");
    std::fs::write(&launcher, contents).unwrap();

    let output = std::process::Command::new("sh")
        .arg(&launcher)
        .arg("origin")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "/home/o'neil/$HOME config|org.opengrimoire.ganbaru.distractions|origin"
    );
    std::fs::remove_dir_all(folder).unwrap();
}
