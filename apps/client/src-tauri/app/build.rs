//! Declares platform cfg aliases for the app composition crate, and the application version.
//!
//! `mobile` matches Android and iOS. `desktop` matches every other target, which mirrors the
//! `cfg(not(any(target_os = "android", target_os = "ios")))` dependency tables in `Cargo.toml`
//! so code gated on `desktop` always has the desktop-only dependencies available.
//!
//! `GANBARU_APP_VERSION` is the version of the `ganbaru` package, which the release workflow
//! keeps equal to the Tauri configuration version, so code without a Tauri runtime, such as an
//! Android background sync pass, reports the same version the updater compares.

use std::path::Path;

/// The manifest of the `ganbaru` package, relative to this crate.
const APP_MANIFEST: &str = "../Cargo.toml";

fn main() {
    println!("cargo:rustc-check-cfg=cfg(desktop)");
    println!("cargo:rustc-check-cfg=cfg(mobile)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={APP_MANIFEST}");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if matches!(target_os.as_str(), "android" | "ios") {
        println!("cargo:rustc-cfg=mobile");
    } else {
        println!("cargo:rustc-cfg=desktop");
    }

    let manifest = std::fs::read_to_string(Path::new(APP_MANIFEST))
        .unwrap_or_else(|error| panic!("read {APP_MANIFEST}: {error}"));
    let version = package_version(&manifest)
        .unwrap_or_else(|| panic!("{APP_MANIFEST} names no package version"));
    println!("cargo:rustc-env=GANBARU_APP_VERSION={version}");
}

/// The `version` of the `[package]` table of `manifest`.
fn package_version(manifest: &str) -> Option<&str> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(value) = line.strip_prefix("version") else {
            continue;
        };
        let value = value.trim_start().strip_prefix('=')?.trim();
        return value.strip_prefix('"')?.strip_suffix('"');
    }
    None
}
