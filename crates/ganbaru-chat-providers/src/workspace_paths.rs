//! Where a path that a provider asks to use lies.

use ganbaru_chat_contracts::protected_paths::path_is_protected;
use std::path::{Component, Path};

/// Reports whether a requested path resolves inside the workspace and names
/// neither repository metadata nor credentials, so an edit to it may be
/// approved without asking.
pub(crate) fn path_is_in_workspace(value: &str, workspace: &Path) -> bool {
    let path = Path::new(value);
    // A `..` is refused in absolute paths too: the walk below stops at the first part that
    // exists, and a program that resolves the rest by text would leave the workspace.
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return false;
    }
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace.join(path)
    };
    let mut existing = candidate.as_path();
    // A link whose target is missing counts as existing, so that it is not mistaken for a new file.
    while std::fs::symlink_metadata(existing).is_err() {
        let Some(parent) = existing.parent() else {
            return false;
        };
        existing = parent;
    }
    let Ok(canonical) = std::fs::canonicalize(existing) else {
        return false;
    };
    let (Ok(resolved), Ok(missing)) = (
        canonical.strip_prefix(workspace),
        candidate.strip_prefix(existing),
    ) else {
        return false;
    };
    !path_is_protected(&slash_path(&resolved.join(missing)))
        && candidate
            .strip_prefix(workspace)
            .map_or(true, |requested| !path_is_protected(&slash_path(requested)))
}

/// Joins normal path components with `/` for the protected-path predicate.
fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::tests::support::TestDirectory;

    #[test]
    fn new_and_existing_files_of_the_workspace_are_inside() {
        let directory = TestDirectory::new("workspace-paths");
        let workspace = std::fs::canonicalize(directory.path()).unwrap();
        std::fs::write(workspace.join("note.txt"), "").unwrap();
        assert!(path_is_in_workspace("note.txt", &workspace));
        assert!(path_is_in_workspace("new/folder/file.txt", &workspace));
        assert!(!path_is_in_workspace("../note.txt", &workspace));
        let escape = format!("{}/missing/../../../outside.txt", workspace.display());
        assert!(!path_is_in_workspace(&escape, &workspace));
        let inside = format!("{}/new/file.txt", workspace.display());
        assert!(path_is_in_workspace(&inside, &workspace));
        assert!(!path_is_in_workspace(".git/config", &workspace));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_workspace_is_outside_even_without_its_target() {
        let directory = TestDirectory::new("workspace-links");
        let workspace = std::fs::canonicalize(directory.path()).unwrap();
        let outside = workspace.parent().unwrap().join("ganbaru-missing-target");
        std::os::unix::fs::symlink(&outside, workspace.join("missing")).unwrap();
        std::os::unix::fs::symlink(workspace.parent().unwrap(), workspace.join("up")).unwrap();
        assert!(!path_is_in_workspace("missing", &workspace));
        assert!(!path_is_in_workspace("up/new.txt", &workspace));
    }
}
