//! Finds the repository a folder belongs to from its directories alone.

use std::path::{Path, PathBuf};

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

/// The parents of `folder` up to the top of its repository, nearest first.
/// Agents also load project configuration from these directories. The list is
/// empty outside a repository and at its top, and it stops before `home` and
/// anything above it, whose configuration is the user's own. `folder` should
/// be canonical.
pub fn repository_parents<'a>(folder: &'a Path, home: Option<&Path>) -> Vec<&'a Path> {
    let Some(top) = nearest_repository_directory(folder) else {
        return Vec::new();
    };
    let home = home.map(canonical);
    folder
        .ancestors()
        .skip(1)
        .take_while(|parent| parent.starts_with(top))
        .take_while(|parent| {
            home.as_ref()
                .is_none_or(|home| !home.starts_with(canonical(parent)))
        })
        .collect()
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("ganbaru-repository-parents-{}", std::process::id()));
            std::fs::create_dir_all(&path).expect("test directory should be created");
            Self(canonical(&path))
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn parents_end_at_the_repository_top_and_before_home() {
        let directory = TestDirectory::new();
        let base = directory.0.as_path();
        let home = base.join("home");
        let repository = home.join("code/repository");
        let folder = repository.join("packages/app");
        std::fs::create_dir_all(&folder).expect("folders should be created");
        assert!(repository_parents(&folder, Some(&home)).is_empty());

        std::fs::write(repository.join(".git"), "gitdir: elsewhere\n").expect(".git should write");
        let packages = repository.join("packages");
        assert_eq!(
            repository_parents(&folder, Some(&home)),
            [packages.as_path(), repository.as_path()]
        );
        assert!(repository_parents(&repository, Some(&home)).is_empty());
        assert_eq!(repository_parents(&folder, Some(&repository)), [packages]);

        std::fs::create_dir_all(base.join(".git")).expect(".git should be created");
        std::fs::remove_file(repository.join(".git")).expect(".git should be removed");
        assert_eq!(
            repository_parents(&repository, Some(&home)),
            [home.join("code")]
        );
    }
}
