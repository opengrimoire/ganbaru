//! Placeholder.

use super::Seed;
use std::path::Path;

pub(crate) async fn seed(_seed: &Seed<'_>, _device_dir: &Path) -> Result<(), String> {
    Err("paired builds are not ready".into())
}
