//! Finds the repository a folder belongs to from its directories alone.

use std::path::Path;

/// Entry that marks the top of a working tree: a directory, or a file in a
/// linked worktree or a submodule.
const REPOSITORY_ENTRY: &str = ".git";

/// The nearest directory, from `folder` upward, that holds a `.git` entry.
/// This is where a repository without a configured work tree keeps its files.
/// `folder` should be canonical, so its parents are the real ones.
pub fn nearest_repository_directory(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .find(|directory| std::fs::symlink_metadata(directory.join(REPOSITORY_ENTRY)).is_ok())
}
