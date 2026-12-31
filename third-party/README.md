# Vendored source

This folder holds third-party source that a package registry does not offer in the reviewed version. The files are exact copies, apart from the changes that a section names. Do not edit them; replace a whole folder when you update it.

## tinyasr

- **Purpose:** The offline speech recognizer of `ganbaru-dictation`.
- **Upstream:** <https://github.com/dkaraush/tinyasr>, commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`.
- **License:** Apache-2.0.
- **Copied:** `Cargo.toml`, `LICENSE`, `README.md`, and `src/`.
- **Changed:** `Cargo.toml` ends with a `[lints.rust]` table that allows unused code. Reason: the Android build denies warnings, and only the C interface reads one field.
- **Reason:** The crates.io release is older and lacks the recognizer changes that Ganbaru uses. The Git history contains the models and is 2 GB, so a Git dependency makes every first build download it.

To update it, copy the same files from the new commit, add the `[lints.rust]` table again, review the difference, and change the commit here. Then do the sample test in `crates/ganbaru-dictation/tests/recognizer.rs` again.
